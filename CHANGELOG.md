# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [4.0.0-rc.4] - 2027-01-02

### Overview

The fourth release candidate is mostly about inputs and edges. A blank
symbol, an empty list, a zero limit or a reversed date range now fails the
same way in the library, REST, GraphQL and MCP, before any request goes
out, where some paths answered with an empty result and cached it (#1410).
Results keep the symbol spelling the caller sent, and a preferred share
such as `TpC` (AT&T preferred C) is no longer read as `TPC` (Tutor
Perini). Yahoo gets it as `T-PC`, and batches, caches, streams and alerts
keep the two apart (#1407, #1400).

Provider failures land in better categories. Throttles read as rate
limits, 5xx outages stay retriable, unknown Alpha Vantage, FRED and
Binance symbols are not found, and a calendar or sector list that lost a
piece to a retriable error says so instead of passing the rest off as
complete (#1408, #1381). A REST 429 caused by an upstream limit carries
the provider's wait in `Retry-After` when the provider gave one (#1390).
Short FMP, Massive and Alpha Vantage charts keep the last New York
sessions, so `1d` on a weekend is Friday instead of nothing (#1401). The
Massive stream stops sending ticks for symbols nobody holds anymore, and
delivers the stock quotes it used to drop (#1400, #1376).

Three regressions from rc.3 are fixed. The portfolio engine's signal log
matches the single-symbol engine again for the same strategy and candles
(#1371). `TpC` and `TPC` in one batch get their own sparks instead of
sharing one (#1407). Risk benchmark metrics pair a bar stamped between
23:00 and 24:00 UTC with the benchmark bar of its own day, not the next
one (#1398). Backtest numbers move too: limit and stop entries test their
exits on the bar they fill (#1377), and float optimizer grids stop at the
last whole step (#1399).

### Upgrade notes

Coming from 3.4, apply the rc.1, rc.2 and rc.3 Upgrade notes first, then
these. No public Rust item is removed or renamed, so code that built
against rc.3 still builds. Three `#[non_exhaustive]` structs gain a field:
`WinLossStats::decisive_win_rate` (#1375),
`BatchCalendarResponse::economic_error` (#1408) and `SymbolError::provider`
(#1383). The breaks below are behavioural: inputs that are now refused,
errors in a different category, and results that change. Each PR lists
its separate breaks.

#### Protective exits on a pending entry's fill bar (#1377)

Backtests that use limit or stop entries give different numbers. Nothing
in the API changed; re-run them.

- On the bar a limit or stop entry fills, its stop-loss, take-profit and
  trailing stop are tested, where they were skipped until the next bar.
  The stop (the tighter of the stop-loss and the trailing stop) is tested
  first.
- A limit filled inside the bar takes its target only if the bar's close
  reaches it. A fill at the open tests the target over the whole bar, like
  a market entry. A stop entry takes its target when the bar reaches it
  without reaching the stop.
- The trailing stop's water mark starts at the entry price on the fill
  bar, and after a limit filled inside the bar the bar's high (low for a
  short) no longer raises it. Strategy `TrailingStop` and
  `TrailingTakeProfit` conditions leave out that pre-fill extreme as well.
- A short or levered limit or stop entry can be margin-called, or ruin the
  run, on the bar it fills, one bar earlier than before.
- Limit and stop entries pay one more bar of borrow fee or margin
  interest, so `Trade::financing_cost` and `total_financing_cost` rise by
  one bar's charge per such trade.

#### A missing Massive stream key is unconfigured (#1386)

- Starting a trade, depth, options chain or Massive price stream with no
  Massive key returns `FinanceError::ProviderNotConfigured`, where it
  returned a `Connect` stream error.
- An `InvalidParameter` from key setup, such as an empty key, also passes
  through as itself.

```rust
// rc.3
Err(FinanceError::Stream { kind: StreamErrorKind::Connect, .. }) => { /* missing key */ }

// rc.4
Err(FinanceError::ProviderNotConfigured { .. }) => { /* missing key */ }
```

#### Retry-After on upstream rate limits (#1390)

- A REST 429 caused by an upstream rate limit, or any other error the
  GraphQL bridge maps to 429, answers in the `RateLimitError` shape the
  server's own limiter uses. `error` is the constant "Rate limit exceeded"
  and the upstream detail moved to `message`.
- `retryAfterSeconds` and the `Retry-After` header are sent only when the
  wait is known. They are no longer guaranteed on every 429, so the
  OpenAPI spec moves to 8.0.0. The server's own per-IP limiter still
  always sends both.
- GraphQL errors for a rate limit with a known wait carry a `retryAfter`
  extension in whole seconds, rounded up.

```json
// rc.3
{ "error": "<upstream message>", "status": 429 }

// rc.4, with Retry-After: 86400
{ "error": "Rate limit exceeded", "status": 429, "message": "<upstream message>", "retryAfterSeconds": 86400 }
```

#### Walk-forward, optimizer ranges and the portfolio engine (#1399)

- `ParamRange::float_range` includes `end` only when it lies a whole
  number of steps from `start`. Bayesian search samples the same grid.
- A reversed float range, or a step of zero or less, expands to nothing,
  as `int_range` already did, so GridSearch errors instead of testing only
  `start`.
- Walk-forward aggregates keep the first bar of every out-of-sample window
  after the first, so volatility, Sharpe, Sortino, Omega and the rolling
  stats move on runs with more than one window. Total and annualised
  return do not change.
- Optimizer error reasons name the real cause, and an all-failed run with
  no data shortfall reports `param: "params"` where it reported
  `"candles"`.
- Levered longs holding unreinvested dividends pay margin interest on the
  debit net of that cash, in both engines, which lowers
  `total_financing_cost` and moves P&L and returns.
- A filled limit or stop entry is one `SignalRecord` marked executed,
  where it was the placement plus a second record, so `total_signals`
  drops by one per fill. Portfolio entry records carry the strategy's
  signal price instead of the bar's close.
- Portfolio runs over data with repeated timestamps process every bar,
  where the earlier of two bars was dropped. A scale-in stops at
  `max_symbol_fraction`, and a margin call only exits symbols that have a
  bar at that step.

```rust
// rc.3: end was forced onto the grid
ParamRange::float_range(0.1, 0.5, 0.15); // [0.1, 0.25, 0.4, 0.5]

// rc.4
ParamRange::float_range(0.1, 0.5, 0.15); // [0.1, 0.25, 0.4]
```

#### Chart events, Massive options symbols and holidays (#1400)

- `ChartEvents::from_parts` combines rows that share a timestamp.
  Dividends and capital gains are summed, differing split ratios multiply,
  and a repeated ratio counts once. FMP and Alpha Vantage events go
  through it, so their same-date rows come back combined.
- Massive dividends leave out long- and short-term capital gain
  distributions, which now come back as capital gains.
- Massive `OptionContract::contract_symbol` is the plain OCC symbol,
  without the `O:` prefix. `OptionContractUpdate::symbol` on the options
  chain stream is unchanged.
- Massive market holidays with a `from` before today's New York date
  return `NotSupported`, since Massive lists upcoming holidays only.
  Later ranges are filtered to the window, where the whole upcoming list
  came back. Under the default routes the local calendar answers first.
- Massive price streams no longer set `PriceUpdate::change` and
  `change_percent` from the day's open, so `PercentChangeAbove` and
  `PercentChangeBelow` alerts never fire on them.

```rust
// rc.3
ChartEvents::from_parts(dividends, splits, gains).to_dividends(); // [(100, 0.5), (100, 1.0)]
assert_eq!(contract.contract_symbol, "O:AAPL250117C00150000");

// rc.4
ChartEvents::from_parts(dividends, splits, gains).to_dividends(); // [(100, 1.5)]
assert_eq!(contract.contract_symbol, "AAPL250117C00150000");
```

#### Chart sessions and New York dates (#1401)

- Alpha Vantage daily, weekly and monthly candles are stamped at 00:00 New
  York (05:00 or 04:00 UTC), where they were stamped at 00:00 UTC. Match a
  bar to a date by converting its timestamp to a New York date.
- An explicit Alpha Vantage range whose `end` falls before New York
  midnight of a day leaves out that day's daily bar. Pass an `end` at or
  after New York midnight of the last day wanted.
- FMP, Massive and Alpha Vantage `1d` and `5d` charts hold the last one or
  five New York sessions for stocks, and the trailing one or five days for
  crypto and forex, where they counted calendar days back from the UTC
  date and came back empty or short on weekends and after holidays.
- The server calendar window ends on the New York date, and `ytd` runs to
  December 31 of the New York year instead of 365 days ahead.

```rust
// rc.3: the 2024-01-05 daily bar
let ts = 1_704_412_800; // 2024-01-05T00:00:00Z

// rc.4
let ts = 1_704_430_800; // 2024-01-05T00:00:00-05:00
```

#### Empty inputs, zero limits and case-insensitive params (#1410)

No signature changes, but inputs that returned an empty or wrong answer
are refused with `InvalidParameter` in the library and 400 or
`invalid_params` on REST, GraphQL and MCP, before any request:

- An empty or all-blank symbol list on every GraphQL batch root, REST
  `?symbols=` and MCP, and a blank single symbol on every single-symbol
  root. A `Ticker` built from a blank, `.` or `..` symbol fails
  `build()`, and `Filings`, `Discovery`, the commodity, futures and index
  handles, transcripts and `EdgarClient::resolve_cik` refuse a blank
  symbol.
- A blank forex currency, EDGAR full-text query, FRED query or series id,
  or CoinGecko coin id, and a coin id holding a comma.
- A zero limit or count: `Tickers::similar_symbols(0)`,
  `finance::yahoo_transcripts` with 0 (was `SymbolNotFound`), press
  releases, insider trades, lookup, search, screeners, crypto and forex
  news, a zero page size on paginated GraphQL fields and REST `limit=0`,
  and a negative GraphQL `transcripts(limit:)` or `edgarSearch(from:)`.
- A reversed range on `TreasuryAuctionQuery`, `FilingSearchFilters`,
  `Tickers::charts_range` and their GraphQL roots.
- A GraphQL batch symbol holding a comma. In `Tickers::quotes` and
  `sparks` such a symbol is a per-symbol error and stays out of the
  request.
- A present but empty `feeds` or `feedStream` source list, and a
  `priceStream` with no symbols.

Other changes in the same PR:

- `Ticker` and `Tickers` trim symbols, drop blank entries, and key batch
  results by the trimmed spelling. An empty `Tickers` answers every batch
  call without a request.
- REST and MCP `region` parse in any case (`us`, `Us`), as GraphQL did.
  The `edgarFacts` taxonomy matches in any case.
- A blank `date` on the options routes, and blank `metrics`, `concepts`,
  taxonomy, `forms` and `risk` benchmark values, count as omitted.
- `Filings::fails_to_deliver` for a share-class symbol such as `BRK.B`
  returns the SEC ticker map's error when the map cannot be loaded,
  instead of an empty list.
- GraphQL stream "unavailable" errors carry status 502 with new message
  text.

```rust
// rc.3
let sims = tickers.similar_symbols(0).await?; // Ok, empty lists
let t = Ticker::builder(" ").build().await?; // built, then failed upstream

// rc.4
let sims = tickers.similar_symbols(5).await?; // 0 is InvalidParameter("limit")
let t = Ticker::builder(" ").build().await;   // Err(InvalidParameter) before any request
```

#### Other results that change

These come from PRs not marked breaking, but code that matches on an
error variant or a value sees them:

- Error categories move across providers (#1408): unknown Alpha Vantage
  symbols and Binance code -1100 are `SymbolNotFound`, not
  `InvalidParameter`. Throttles from Kraken, GDELT, BLS, Treasury yields
  and several scrapers are `RateLimited`, the BLS daily threshold with a
  one-day `retry_after`. FiscalData, FINRA and CFTC 5xx replies and World
  Bank id 105 stay retriable. A rejected OpenFIGI key and an Alpha Vantage
  bad-key message are `AuthenticationFailed`, and a Yahoo crumb is
  `AuthenticationFailed` only when it is refused.
- `Ticker::calendar` returns an error, and `Tickers::calendar` reports it
  per symbol or in `economic_error`, when an extra monthly options chain
  or the economic release dates fail with a retriable error (#1408).
  Sector performance and sector P/E fail when any sector fails
  transiently, and so does a Nasdaq calendar range when any day does.
- An unknown FRED series is `SymbolNotFound`, not `InvalidParameter`
  (#1381). GDELT news for a symbol under 5 characters is `NotSupported`,
  so routed news moves on to the next provider (#1380). The CFTC
  reversed-range error names `to` and `from` (#1388).
- Yahoo gets a preferred-share symbol in its own spelling (`TpC` as
  `T-PC`), so a mixed-case symbol shaped like one, such as `AApL`, is sent
  as `AA-PL` and reported not found instead of answering as `AAPL`
  (#1407). Massive keeps the lowercase `p` of a preferred share and
  uppercases every other stock ticker (#1400).
- `RiskSummary::kelly_criterion` counts only decisive periods, so it rises
  for series with flat periods (#1375). `DividendAnalytics::cagr` compares
  annual totals and returns `None` for histories shorter than about two
  years (#1398).
- `IndicatorsSummary` fields are `None` when the indicator is undefined on
  the final bar, where they held an earlier bar's value (#1374). Empty A/D
  and balance of power input and single-bar ZigZag input return
  `InsufficientData`, single-bar OBV and true range return a value, and
  HMA, DEMA and TEMA report the need `warmup_bars` reports (#1378,
  #1398).
- A trailing stop tighter than the stop-loss fills before the stop-loss
  and the take-profit on the same bar (#1372). Walk-forwards whose
  `step_bars` exceeds `out_of_sample_bars` annualise over the
  out-of-sample spans only (#1373).
- FMP earnings surprises list only reported quarters, and FMP
  congressional trades include the House, newest first (#1402).

REST, GraphQL and MCP clients should also read the server and MCP
changelogs for the new 400s, the 429 body and the calendar's
`economicError`.

### Changes by area

#### Risk, dividends and indicators (#1398)

- Fixed `RiskSummary::from_candles` to pair the asset and benchmark on the
  exact UTC date. A bar stamped between 23:00 and 24:00 UTC was paired
  with the next day's benchmark bar, a regression from rc.3. The one-hour
  DST allowance now applies only on the exchange-offset path
  `Ticker::risk` uses.
- `DividendAnalytics::cagr` compares the totals of the first and last
  12-month windows, so a semi-annual payer growing 5% a year reads 5%
  instead of 14.3%. It returns `None` when the windows overlap.
- `dema` and `tema` check their full need (`2p - 1` and `3p - 2`) up front
  and report it in `InsufficientData`.
- A huge period returns `InsufficientData` across ADX, Aroon, choppiness,
  CMO, Coppock, DEMA, HMA, MACD, MFI, momentum, ROC, RSI, stochastic,
  stochastic RSI, TEMA and Ichimoku, where it panicked or wrapped around.
  `Indicator::warmup_bars` saturates.
- ZigZag starts a trend on a series that swings around its first bar,
  measuring from the running high and low.

#### Backtest walk-forward, optimizer and portfolio engine (#1399)

- Walk-forward aggregates stitch every bar of every out-of-sample window.
- Float grids count whole steps and stop at the last one. Reversed ranges
  and non-positive steps expand to nothing. Integer ranges near
  `i64::MAX` stop without overflow, where they panicked or looped.
- GridSearch and BayesianSearch errors name an empty range or the counts
  of data-starved and failed evaluations.
- The portfolio margin call only liquidates symbols with a bar at the
  current step, instead of filling at a stale close.
- Unreinvested dividend cash is netted from the margin loan in both
  engines.
- A filled limit or stop entry logs one executed signal. Portfolio entries
  log the signal price.
- Portfolio bars that share a timestamp all run, and a scale-in is capped
  at `max_symbol_fraction`, logged unexecuted when the cap is full.

#### Massive streams, ticker case, chart events and holidays (#1400)

- Massive stream sessions drop trades, books, prices and options for
  symbols no longer subscribed, keep a channel another alias (`SPX` and
  `I:SPX`) still needs, and prune expired option contracts once per New
  York date.
- Forex and crypto pairs match across `/` and `-` and go to Massive with a
  dash (`C.EUR-USD`). The quote currency of a pair is reported in full
  (`BTC-USDT` gives `USDT`). A forex event with a string exchange id
  decodes instead of failing.
- The options `*` wildcard subscribes trades only and the index wildcard
  `V.*`. A blank symbol subscribes nothing, where it subscribed `T.O:*`.
- Massive stock tickers go out uppercase except for a preferred share's
  `p`, so a lowercase chart or short interest request answers instead of
  coming back empty.
- `AlertEvaluator` matches rule and tick symbols across ASCII case, `/`
  and `-`, and a leading `I:`, keeping a preferred share apart from its
  uppercase ticker. Yahoo stream symbols share one subscription across
  case.
- Massive `contract_symbol` drops `O:`, capital gain distributions move
  out of dividends, holidays are filtered to the range, and
  `ChartEvents::from_parts` combines rows sharing a timestamp.

#### Chart sessions, New York dates and market calendars (#1401)

- FMP, Massive and Alpha Vantage `1d` and `5d` charts keep the last New
  York sessions for stocks and the trailing days for crypto and forex. A
  Sunday `1d` EURUSD chart holds Friday's last trading day.
- Massive charts end their request on the UTC date, so crypto and forex
  bars after New York midnight are kept.
- FMP ranges query by New York day, Alpha Vantage `ytd` starts at New York
  midnight on January 1, and keyed BLS requests take their years from the
  New York date.
- The NYSE holiday calendar dates its rules (MLK Day from 1998, Monday
  holidays from 1971) and lists unscheduled full-day closures since 1970,
  such as 2001-09-11 to 14 and 2025-01-09.
- FRED release dates drop phantom fill runs that cross a window edge, in
  `release_dates()` and the market calendar.

#### Provider fields (#1402)

- FMP earnings surprises skip quarters with no reported EPS, congressional
  trades merge the House and Senate newest first, an addition-only index
  change has no removed symbol, and an ETF holding's description is its
  name.
- Alpha Vantage WTI, Brent and natural gas quotes use daily points. The
  other commodities are monthly and report no change.
- Binance takes the base ticker from the requested id and names the chart
  currency for any quote asset. CoinGecko charts carry their symbol and
  quote currency.
- FRED `asOf` series report their id, FiscalData refuses a passthrough of
  a dataset that stacks several series per date and reads each day's
  closing TGA balance, World Bank titles use a comma separator, and GDELT
  returns the newest articles first.
- A Yahoo transcript with no fiscal year has `year: None`, StockAnalysis
  news maps Yahoo suffixes to the right exchanges, and
  `Ticker::edgar_submissions` and `edgar_company_facts` honour a
  configured EDGAR endpoint.

#### Stream commands and feed subscriptions (#1403)

- `/v2/stream` answers a command that names nothing to do, or only blank
  symbols, with an error frame and keeps the socket open, where it idled
  until the 90-second close.
- Symbols named only by an alert rule are released when the rules are
  replaced or cleared, and the first-frame batch limit counts distinct
  symbols.
- `/v2/feeds/stream` refuses a subscribe that names no source instead of
  subscribing the four defaults, and an empty unsubscribe releases
  nothing.
- Two feed clients whose sources list the same link both get it. The
  shared hub deduplicates per source, and each client is sent a URL once.
- `/graphql/ws` refusals carry `RATE_LIMITED`/429 or `BAD_REQUEST`/400,
  and `websocket_connections_active` counts a socket once its upgrade
  completes.

#### Server cache (#1404)

- Symbol details without a CIK are cached for 15 minutes, not 24 hours.
  Trending, lookup and backtest results with a failed enrichment or
  dividend fetch are not cached, and a sector list missing a sector is
  cached for at most 120 seconds.
- A closed-market TTL ends at the next weekday 09:30 New York, and a fetch
  that finishes inside the session gets the open TTL.
- Crypto pairs, `=X` currencies and `=F` futures always take the open TTL.
- A Yahoo sector with no positive trailing P/E is listed with `pe: null`.

#### MCP tools (#1406)

- `run_backtest` refuses a malformed `equity_cursor` or `trades_cursor`
  with invalid params, where it returned page 1.
- Batch `get_chart`, `get_dividends` and `get_indicators` treat an empty
  `fields` like an omitted one, and a `fields` list of only unknown names
  falls back to the defaults instead of failing to parse.
- Tool descriptions match the server: `get_edgar_facts` returns headline
  us-gaap concepts unless `concepts` is given, protocol TVL takes a
  DefiLlama slug, and commodity and futures examples use Yahoo symbols
  (`GC=F`, `ES=F`).

#### Symbol spelling and preferred shares (#1407)

- Server results carry the spelling the caller sent on a cache hit, for
  single-symbol roots, batch quotes, sparks, calendar events and FRED
  series ids.
- `Tickers::quotes` and `sparks` request each symbol once and copy the
  answer to every casing on the handle. `resolve_symbol` prefers an exact
  spelling. A batch holding `TpC` and `TPC` no longer gives both the same
  spark, a regression from rc.3.
- Server cache keys fold ASCII case only, so `mſft` no longer shares
  `MSFT`'s entry, and keep a preferred share apart from its uppercase
  ticker.
- Yahoo gets preferred shares as it spells them (`TpC` as `T-PC`, `ABRpD`
  as `ABR-PD`) for quotes, sparks, the price stream, charts, options,
  financials and transcripts, and its `T-PC` echo maps back to the
  caller's spelling.
- The logo lookup on the per-symbol quote fallback finds the logo for a
  lowercase symbol.

#### Provider errors and partial results (#1408)

- Error categories are fixed per provider, as listed under Upgrade notes.
- `Ticker::calendar` and `Tickers::calendar` report a retriable failure of
  an extra options chain or the economic release dates, with
  `BatchCalendarResponse::economic_error` for the latter.
- Sector performance, sector P/E and Nasdaq calendar ranges fail on a
  retriable failure instead of returning the pieces that loaded.
- A `SymbolNotFound` raised without a symbol names the requested one.
- The server does not cache a calendar with an economic error or batch
  quotes whose logo fetch failed.

#### FMP quotes (#1409)

- FMP equity quotes fill `short_name`, `long_name`, `regular_market_time`
  and the 52-week high and low. Index and commodity quotes carry their
  timestamp.

#### Empty inputs, zero limits and case-insensitive params (#1410)

- The refusals, trimming and case handling are listed under Upgrade
  notes.

#### Documentation (#1412)

- Alpha Vantage chart bars keep the as-traded close at every interval; a
  split reads as a price gap. Weekly and monthly bars carry `adj_close`.
- `BollingerMeanReversion` and `DonchianBreakout` exit at the middle band
  or channel by default. `PortfolioResult::symbols` describes trades made
  inside the portfolio, and the allocation modes state their caps.
- Indicator warmup counts, Parabolic SAR, error-handling tables,
  `retry_after`, crypto quote windows, futures symbols (`ES=F`, `ESZ6`),
  streaming reconnect backoff and the `/v2/stream` payload example match
  the code.

### Other fixes

#### Backtesting

- The portfolio engine logs signals like the single-symbol engine: entries
  while holding and exits while flat are logged unexecuted, and a weak
  re-evaluation after a full exit is not logged. This fixes a regression
  from rc.3 (#1371).
- A trailing stop is treated as a stop: the tighter of it and the
  stop-loss fills before the take-profit (#1372).
- Walk-forward aggregates annualise over the out-of-sample spans only
  when windows are spaced apart (#1373).

#### Risk and indicators

- The indicator summary reports the final bar (#1374).
- The risk Kelly criterion is sized on decisive periods only, through
  `WinLossStats::decisive_win_rate` (#1375).
- Indicator length guards match `warmup_bars` for HMA, A/D, balance of
  power, ZigZag, OBV and true range (#1378).

#### Providers

- Massive stock quotes with a single condition code parse instead of
  being dropped (#1376).
- Binance 418 and 429 carry `retry_after` (#1379).
- GDELT passes on symbols under 5 characters (#1380).
- An unknown FRED series is not found (#1381).
- Massive index charts default volume to zero instead of failing, and
  index snapshots report a price (#1382).
- The CFTC range error names `to` and `from` (#1388).

#### Batches and server

- Batch symbol errors are rendered through client messages, so they no
  longer leak setup advice or request URLs (#1383).
- A spark chunk with one bad symbol keeps the valid ones (#1384).
- GraphQL symbol arguments are capped at 128 characters (#1385).
- Cached market hours end at the next open or close (#1391).
- Lookup results are translated after enrichment (#1392).

#### Streaming

- `EconomicStream::add_series` polls a new series at once, so a release
  right after it is added is emitted (#1387).
- Stream handshakes time out at 10 seconds, Massive pings every 30 seconds
  and reconnects after 90 seconds of silence, and the server's hubs no
  longer await upstream commands under their lock (#1389).

### Dependencies

- Update crates with published advisories, in the workspace and
  `fuzz/Cargo.lock` (#1415)
- Bump rust from `e7e97f5` to `47145dc` in /mcp and /server (#1367, #1368)
- Bump debian from `e67eeea` to `8fc2319` in /mcp and /server (#1366,
  #1369)

### Internal

- Pin rust-toolchain to a commit on its master branch (#1416)
- Bump step-security/harden-runner from 2.23.0 to 2.24.1 (#1397)
- Bump taiki-e/install-action from 2.90.8 to 2.91.9 (#1395, #1418)
- Bump sigstore/cosign-installer from 4.1.2 to 4.1.4 (#1394)
- Bump rui314/setup-mold to `994fdad` (#1396)
- Bump EmbarkStudios/cargo-deny-action from 2.1.1 to 2.1.5 (#1393)
- Bump zizmorcore/zizmor-action from 0.8.0 to 0.9.2 (#1417)
- Bump github/codeql-action/upload-sarif from 4.39.3 to 4.39.7 (#1419)
- Bump astral-sh/setup-uv from 10.2.0 to 10.4.2 (#1420)

## [4.0.0-rc.3] - 2026-12-28

<!-- soothfast:notes -->
### 📖 Overview

The third release candidate is ready for the new year. House trade lookups
failed for the first days of every year until the Clerk posted the new
archive, and Treasury yields without a year failed from New Year's Eve in
New York until Treasury posted the new file. Both now fall back to the
previous year (#1236, #1302). Treasury auctions come from TreasuryDirect,
since FiscalData's auction tables stopped updating in October (#1305).

Most of the rest is about telling a failure from an empty answer. A
provider that fails no longer turns into an empty list, a not-found or a
missing symbol: calendar and indices report failed symbols beside their
results, a calendar whose options fetch failed says so, a Yahoo news
outage or a blocked Senate scan is an error, and when every provider
fails, dispatch returns the error most worth retrying. The fixes also
correct backtest warmups, higher-timeframe bars, annualisation on hourly
bars, and forex prices from Massive and Alpha Vantage.

Missing data is now a not-found instead of a malformed response, so it
answers 404 and lets the next provider try: an EDGAR company with no
employee count or proxy statement, an unknown CoinGecko coin or World Bank
indicator, a quarter with no earnings call (#1350, #1331, #1352). Yahoo
share counts are company-wide for multi-class companies (#1325, #1351).

### ⬆️ Upgrade notes

Coming from 3.4, apply the rc.1 and rc.2 Upgrade notes first, then these.
The type changes below fail to compile. The rest change results with no
change on your side; each entry under "Results that change" says what
moved.

**Types**

- `EarningsSurprise::date` is replaced by `period_end`, the quarter the
  result covers, and `report_date`, the day it was announced (#1227).
- `TranscriptParagraph::start` and `end` are `Option<f64>`, `None` for a
  paragraph without timing where they were `0.0` (#1289).
- `FactUnit::filed` is `filing_date`, and `CalendarDetail::Ipo`'s
  `actions` is `status`. JSON, GraphQL and DataFrame names are unchanged
  (#1288).
- `TreasuryAuction::record_date` and `UpcomingAuction::record_date` are
  removed. For a held auction it repeated `issue_date`; read that instead
  (#1305).
- `EventKind` variants are non-exhaustive. Code outside the library can no
  longer construct one, and destructures it with `..`, such as
  `EventKind::ExDividend { amount, .. }` (#1281).
- `ExchangeCode::Tyo` and `ExchangeCode::Krx` are removed, and "TYO" and
  "KRX" no longer parse. Neither matched anything in a screener. Use
  `ExchangeCode::Jpx` for Tokyo, and `ExchangeCode::Ksc` (KOSPI) or
  `ExchangeCode::Koe` (KOSDAQ) for Korea (#1283).
- `ScreenerPeerGroup::UsFundTechnology` is removed. It matched no rows;
  screen funds with `FundCategory.is(ScreenerFundCategory::UsTechnology)`
  instead (#1303).
- `"1M"` no longer parses as an `Interval`. It read as one minute, where
  most tools read it as one month. Write `"1m"` or `"1mo"`. "2M", "5M",
  "15M" and "30M" still parse as minutes (#1301).

**Results that change**

- `CryptoQuote::symbol` is the base ticker (`BTC`) from every provider.
  Massive returned `X:BTCUSD`, FMP `BTCUSD` and Alpha Vantage the casing
  passed in. From Massive, `CryptoQuote::id` is the requested `BTC`
  (#1287).
- `ForexQuote::price` from Massive and Alpha Vantage is the bid-ask
  midpoint where it was the bid, half a spread higher. Read `bid` for the
  old value (#1257).
- Annualised metrics count a session's partial last bar. Hourly and
  90-minute US equity bars count 7 and 5 bars a session, 1,764 and 1,260 a
  year where they used 1,638 and 1,092, and 90-minute bars over a 23-hour
  futures session count 16 a session, 4,032 a year. An hourly Sharpe ratio
  reads about 3.8% higher. Intervals that divide the session evenly are
  unchanged (#1309).
- A 5d higher timeframe is one bar per local trading week, closing on the
  week's last candle, where it was fixed five-day windows counted from
  1970. Backtests that read a 5d timeframe change (#1285).
- `RsiReversal`, `DonchianBreakout` and strategies built on `lag`,
  `highest` or `lowest` start one bar later, and a strategy that reads a
  scoped custom series starts where that series is first defined (#1260,
  #1262).
- `Ticker::calendar` returns the options error when the options fetch
  fails, and `Tickers::calendar` reports it in `errors` under the symbol
  and keeps the events that loaded. Having no options provider is not a
  failure (#1304, #1323). The calendar window opens on
  today's New York date, so today's dividends and expirations stay in all
  day (#1307).
- `etf_profile` on a symbol that is not a fund returns `SymbolNotFound`
  from Yahoo and FMP, where it returned an empty profile (#1255).
- When every provider fails, the error returned is the most useful one: a
  retriable error, a lost Yahoo session included, beats a not-found, and a
  not-found beats a key or plan error (#1300, #1333). A Yahoo news outage returns the upstream error, not
  `SymbolNotFound` (#1282), and a Senate scan whose report pages all fail
  is an error, not an empty result (#1316).
- Massive answers a dated options request with no contracts as not found,
  so the next options provider is tried. With Massive as the only options
  provider, that date is an error where it was an empty chain (#1315).
- Crypto and forex market news carry a sentiment score with the
  `sentiment` feature, like every other news call (#1314).
- Yahoo `shares_outstanding`, in quotes and in symbol details, is the
  company-wide count where it was the class's, so Alphabet and other
  multi-class companies read higher. A zero count is `None` (#1325,
  #1351).
- Missing data returns `SymbolNotFound` where it returned
  `ResponseStructure`: an EDGAR company with no employee count tag or no
  DEF 14A, Massive float with no results, and a Yahoo transcript or
  earnings call that isn't listed. An unknown CoinGecko coin and an
  unknown World Bank indicator are `SymbolNotFound` too, and none of them
  count against provider health (#1350, #1331, #1352).
- An unknown `vs_currency` on the CoinGecko coin list is
  `InvalidParameter`, and a rejected BLS key is an authentication error
  (#1349, #1329).
- The Yahoo transcript list fails on a timeout, rate limit or server
  error instead of returning fewer transcripts. When none of the listed
  transcripts can be read, it returns that parse error (#1330, #1350).
- Alpha Vantage `options(None)` returns the first chain that hasn't
  expired, and its expiration dates leave out past ones (#1348).
- `fear_and_greed_crypto(0)` returns `InvalidParameter`. It sent
  `limit=0`, which the upstream reads as the full history (#1353).
- The raw `ichimoku_lagging_span_*` key in a backtest holds the close
  from 26 bars back, as `IchimokuLaggingRef` already did, where it held
  the close 26 bars ahead. No built-in strategy reads it (#1324).
- `by_year` and `by_month` measure `time_in_market` from every trade
  open during the period, so a position held across a year end counts in
  both years. With `close_at_end(false)`, the whole-run `max_idle_secs`
  counts the gap before a position still open at the end (#1334, #1344).
- MACD accepts input exactly as long as its warmup and returns a value
  where it returned `InsufficientData` (#1335).
- A route given a combined set such as `Capability::QUOTE |
  Capability::CHART` routes each capability in it, where it was ignored,
  and a route for `Capability::NONE` fails `build` (#1332).
- `Providers::health()` leaves out `InvalidParameter` and
  `ProviderNotConfigured`, which are the caller's (#1354).
- FRED release dates, year-to-date dividends and splits, FMP's YTD chart,
  the local holiday calendar's default window and Yahoo's year-to-date
  intraday check take today from the New York date (#1328, #1355).
- EDGAR full-text search with only `from` or only `to` fills the other
  bound, where it came back unfiltered (#1326). EDGAR press releases come
  from exhibit 99.1 instead of the largest EX-99 file, and titles skip
  zero-width text and inline XBRL headers (#1327, #1343).
- `finance::lookup` reads Yahoo's percent change, which was always
  `None` (#1336).

REST, GraphQL and MCP clients should also read the server and MCP
changelogs: calendar and indices return objects, upstream failures answer
502, the risk default is one year, and several fields are renamed or
nullable.
<!-- /soothfast:notes -->

### 💥 Breaking changes

- Read Treasury auctions from TreasuryDirect (#1305)
- screener: Drop an empty peer group value (#1303)
- Reject "1M" as an ambiguous interval (#1301)
- Report the base ticker on CryptoQuote (#1287)
- server: Answer upstream failures with 502 (#1291)
- Return errors from calendar and indices (#1293)
- server: Default risk range to one year (#1290)
- Use Yahoo's codes for Tokyo and Korea (#1283)
- server: Use serde enum names in GQL streams (#1284)
- Make EventKind variants non-exhaustive (#1281)
- Include start on EDGAR facts data points (#1294)
- Make transcript paragraph times optional (#1289)
- Standardize filing and IPO field names (#1288)
- Bucket 5d resampling by trading week (#1285)
- Make coin tvl fields nullable (#1286)
- Split the earnings surprise date in two (#1227)

### ✨ Features

- Add Nano (XNO) to crypto coin ids (#1208)

### 🐛 Fixes

- Report missing provider data as not found (#1350)
- Escape control characters in GraphQL strings (#1361)
- Keep stream sockets open when emptied (#1347)
- Label batch results with caller's symbols (#1363)
- Cache market status for a short TTL (#1362)
- Cap forex news and free-text arguments (#1360)
- Keep caller errors out of provider health (#1354)
- Take New York dates for calendar defaults (#1355)
- Map unknown World Bank ids to not found (#1352)
- Reject a zero fear and greed limit (#1353)
- Use company-wide Yahoo shares in details (#1351)
- Skip expired Alpha Vantage expirations (#1348)
- Map CoinGecko list vs_currency to a 400 (#1349)
- Cap and validate MCP batch chart calls (#1345)
- Report unconfigured MCP providers as internal (#1346)
- Count every held position in max idle time (#1344)
- Report an unknown symbol as invalid MCP params (#1338)
- Measure period time in market from held time (#1334)
- Skip hidden and zero-width text in EDGAR titles (#1343)
- Drop blank symbols from REST batch lists (#1341)
- Default GraphQL risk interval to 1d (#1340)
- Describe sector history's real query params (#1339)
- Cap EDGAR search and GDELT text arguments (#1337)
- Read the lookup percent change (#1336)
- Accept MACD input of exactly its warmup (#1335)
- Rank a retriable auth failure as retriable (#1333)
- Route each capability in a combined set (#1332)
- Take today from the New York date (#1328)
- Map unknown CoinGecko coins to not found (#1331)
- Fail the transcript list on a retriable error (#1330)
- Report a rejected BLS key as an auth error (#1329)
- Pick EX-99.1 as the EDGAR press release (#1327)
- Use company-wide Yahoo share counts (#1325)
- Send both dates on a one-sided EDGAR search (#1326)
- Stop the Ichimoku lagging key leaking closes (#1324)
- Answer calendar without an options provider (#1323)
- Release feed sources on every exit path (#1320)
- Cap the sources one feeds socket holds (#1319)
- Reject a zero page limit in run_backtest (#1318)
- Fail a Senate scan whose report pages all fail (#1316)
- Score crypto and forex news sentiment (#1314)
- Let Massive pass on an expiry with no contracts (#1315)
- Cap coin TVL history fetches per request (#1313)
- Open the calendar window on the New York date (#1307)
- Count a session's partial last bar in a year (#1309)
- Report failed options fetches in calendar (#1304)
- Quote Alpha Vantage batches past 100 symbols (#1306)
- Keep batch data when fields name its fields (#1311)
- Count open positions in walk-forward market time (#1310)
- Drop Kraken's repeated open candle (#1308)
- Keep treasury yields working in a new year (#1302)
- Report the most useful error when every provider fails (#1300)
- server: Total stream symbols across sockets (#1280)
- feeds: Allow '>' inside a quoted attribute (#1271)
- yahoo: Error from sector P/E when all fail (#1268)
- yahoo: Report a news outage as an error (#1282)
- server: Keep reused socket ids counted (#1276)
- backtest: Report zero return for unfunded symbols (#1250)
- massive: Keep option wildcards to their root (#1264)
- yahoo: List earnings surprises newest first (#1259)
- Price forex quotes at the bid-ask midpoint (#1257)
- server: Skip cache on calendar errors (#1292)
- server: Skip cache when chart events fail (#1278)
- server: Finish commands before teardown (#1279)
- server: Keep batch data for chosen fields (#1277)
- crypto: Leave first trade date unset (#1273)
- congress: Match share classes in either form (#1272)
- server: Honor Accept-Language order and q=0 (#1275)
- Keep the batch error category per symbol (#1270)
- Key batch sparks by the requested symbol (#1269)
- coingecko: Fill the crypto 24h change and range (#1267)
- alphavantage: Keep ETF sector weightings (#1266)
- mcp: Request search quote and news counts (#1265)
- backtest: Wait for scoped custom series (#1262)
- Score batch news sentiment like Ticker (#1263)
- kraken: Send no Terra LUNA to Terra Classic (#1261)
- alphavantage: Order economic series oldest first (#1258)
- backtest: Size OOS lookback in whole HTF bars (#1256)
- massive: Drop a zero 24h range from crypto (#1254)
- server: Cache FX and futures quotes briefly (#1245)
- risk: Count a return to the peak as recovery (#1252)
- translation: Build offline models and keep them apart (#1253)
- backtest: Leave SQN undefined for equal returns (#1251)
- backtest: Count the previous bar in warmups (#1260)
- Error from etf_profile for a non-fund (#1255)
- backtest: Mark a stop entry on its fill bar (#1249)
- backtest: Keep same-bar portfolio reversals (#1242)
- backtest: Size commission_fn entries to fit (#1240)
- backtest: Measure interleaved same-calendar bars (#1246)
- streaming: Keep the newest news in a big poll (#1248)
- yahoo: Send news and transcripts via the proxy (#1247)
- edgar: Accept a null exchange in submissions (#1239)
- risk: Pair coarse bars across DST changes (#1243)
- server: Expire the latest transcript daily (#1244)
- massive: Follow every short data page (#1241)
- edgar: Keep inline XBRL docs of ex tickers (#1238)
- edgar: Strip footnote marks inside pay table cells (#1237)
- house: Treat a missing year archive as empty (#1236)
- error: No retry delay for rejected keys (#1232)
- yahoo: Merge weekly bars split by max chunk cuts (#1215)
- alphavantage: Skip missing commodity points (#1223)
- risk: Annualise futures over 23h sessions (#1235)
- backoff: Saturate delays at Duration::MAX (#1234)
- calendar: Keep time when detail is selected (#1230)
- feeds: Take an Atom entry's alternate link (#1233)
- streaming: Keep alerts fired on missing data (#1231)
- calendar: Reject out-of-range holiday years (#1228)
- server: Stop windowing holidays and status (#1229)
- server: Close sockets that reuse an operation id (#1226)
- server: Match stream symbols case-insensitively (#1225)
- alphavantage: Split quoted CSV fields (#1222)
- server: Unsubscribe feed sources a socket holds (#1224)
- massive: Reject non-ASCII option symbols (#1218)
- chart: Filter ranged candles to the window (#1219)
- backtesting: Count open positions in portfolio metrics (#1221)
- massive: Page the options greeks refresh (#1217)
- quote: Map change and previous close (#1220)
- binance: Keep SymbolNotFound to code -1121 (#1214)
- edgar: Skip dollar sign cells in compensation rows (#1211)
- yahoo: Stop stream heartbeat when session ends (#1216)
- cftc: Map NG=F to the NYMEX natural gas code (#1213)
- Pass the new unnecessary_lazy_evaluations lint (#1212)

### ⚡ Performance

- Share one DefiLlama lite list download (#1312)

### 📝 Documentation

- Correct enum spelling and provider notes (#1357)
- Note open position totals in periods (#1356)
- Name every ETF and company profile provider (#1342)
- Say crypto and forex news fall back to GDELT (#1317)
- Correct three field descriptions (#1274)

### 🔧 Internal

- Keep the MCP batch complexity test offline (#1358)
- Accept new probe fields into probes.lock (#1322)
- Accept new probe fields into probes.lock (#1299)
- Turn on the soothfast accept comment (#1297)
- Bump soothfast to 0.17.1, one lock file per docs bind (#1295)
- Stop starting the SDK publish on tags (#1296)
- Check indicators against TA-Lib (#1123)
- Give the SDK publish plain cargo output (#1206)
- Start the SDK publish from the tag workflow (#1205)

---

### 🔍 API surface

```
ADDED    finance_query::providers::config::ProvidersBuilder::build
CHANGED  finance_query::BatchCalendarResponse (body)
CHANGED  finance_query::CalendarDetail (signature)
CHANGED  finance_query::CryptoQuote (body)
CHANGED  finance_query::EarningsSurprise (signature)
CHANGED  finance_query::EdgarSubmissions (body)
CHANGED  finance_query::EventKind (body)
CHANGED  finance_query::ExchangeCode (signature)
CHANGED  finance_query::FactUnit (signature)
CHANGED  finance_query::LookupQuote (body)
CHANGED  finance_query::MarketCalendarEntry::vec_to_dataframe (body)
CHANGED  finance_query::ProvidersBuilder (body)
CHANGED  finance_query::ScreenerPeerGroup (signature)
CHANGED  finance_query::ScreenerQuote (body)
CHANGED  finance_query::TranscriptParagraph (signature)
CHANGED  finance_query::TreasuryAuction (signature)
CHANGED  finance_query::UpcomingAuction (signature)
CHANGED  finance_query::backtesting::BacktestConfig (body)
CHANGED  finance_query::backtesting::PerformanceMetrics (body)
CHANGED  finance_query::backtesting::config::BacktestConfig (body)
CHANGED  finance_query::backtesting::result::metrics::PerformanceMetrics (body)
CHANGED  finance_query::finance::fear_and_greed_crypto (body)
CHANGED  finance_query::finance::news (body)
CHANGED  finance_query::fred::release_dates (body)
CHANGED  finance_query::indicators::macd (body)
CHANGED  finance_query::indicators::macd::macd (body)
CHANGED  finance_query::providers::config::ProvidersBuilder (body)
CHANGED  finance_query::quote::NetSharePurchaseActivity (body)
CHANGED  finance_query::risk::drawdown::max_drawdown (body)
CHANGED  finance_query::risk::max_drawdown (body)
CHANGED  finance_query::ticker::core::Ticker::news (body)
CHANGED  finance_query::tickers::core::Tickers::charts (body)
CHANGED  finance_query::tickers::core::Tickers::quotes (body)
CHANGED  finance_query::tickers::core::corporate::BatchCalendarResponse (body)
```


## [4.0.0-rc.2] - 2026-12-21

<!-- soothfast:notes -->
### 📖 Overview

The second release candidate finishes the 4.0 API and fixes what rc.1
reported wrong. Every CIK is a `u64`, an optional value is an `Option`
where a provider leaves it out (similar-symbol scores, insider roles),
the TTM ratios and `CompanyProfile`'s market cap follow the names the rest
of the models use, and the optimizer reports scores that tell an unbounded
ratio from a missing one. The fixes make the numbers right: backtests fill
gapped trailing stops, mixed-calendar portfolio orders and same-bar
scale-ins the way the bar allows, warmup covers every reference a strategy
reads, CMO, CMF, VWMA and Coppock stop reading rounding residue, and the
Massive, EDGAR, Alpha Vantage, FRED, Kraken and Wikipedia adapters return
the data their endpoints send instead of a page of it, an empty answer or
another issuer's. A provider that has nothing for a request now says so
with an error, so dispatch moves on to the next provider, and a rejected
API key is no longer retried.

### ⬆️ Upgrade notes

Coming from 3.4, apply the rc.1 Upgrade notes first, then these. The type
changes below fail to compile. The rest change results with no change on
your side; each entry under "Results that change" says what moved.

**Types**

- Every CIK is a number. `CompanyProfile::cik`, `StockListing::cik`,
  `SymbolDetails::cik` and `IndexConstituent::cik` are `Option<u64>` where
  they were `Option<String>`, and `FilingSearchHit::ciks` is `Vec<u64>`.
  The zero padding is gone; `format!("{cik:010}")` gives the 10-digit form
  back. The DataFrame columns are `u64` and `list[u64]` (#1177).
- `CompanyProfile::market_capitalization` is `market_cap`, and its JSON key
  is `marketCap` (#1178).
- Five `RatiosTtm` fields are renamed to the `price_to_*` and `debt_to_*`
  pattern the struct already uses (#1180):

| rc.1 | rc.2 |
|---|---|
| `price_earnings_ratio` | `price_to_earnings_ratio` |
| `price_to_free_cash_flows_ratio` | `price_to_free_cash_flow_ratio` |
| `debt_ratio` | `debt_to_assets_ratio` |
| `debt_equity_ratio` | `debt_to_equity_ratio` |
| `interest_coverage` | `interest_coverage_ratio` |

- `SimilarSymbol::score` is `Option<f64>`. Yahoo scores peers; FMP and
  Massive don't, and leave it `None` where they reported 0.0.
  `score.unwrap_or_default()` keeps the old reading (#1172).
- `InsiderTrade::is_director`, `is_officer`, `is_ten_percent_owner` and
  `is_derivative` are `Option<bool>`, with `None` where the provider
  doesn't report the role. EDGAR fills them from the filing, FMP fills the
  three roles from `typeOfOwner`, and Alpha Vantage leaves them `None`.
  From FMP, `officer_title` now holds only the title, such as
  `Chief Executive Officer` (#1173).
- `RatingConsensus` counts (`strong_buy`, `buy`, `hold`, `sell`,
  `strong_sell`) are `i32`, like `AnalystRecommendation`'s, and their
  DataFrame columns are `Int32` (#1179).
- `PastQuarterlyReturns::returns` holds `QuarterlyReturn` entries, a `year`
  and `q1` to `q4` as `FormattedValue<f64>`, where it held
  `serde_json::Value`. `entry.q1.as_ref().and_then(|v| v.raw)` reads a
  quarter. The DataFrame keeps its shape (#1182).
- `Discovery::listing_status` and `DiscoveryProvider::fetch_listing_status`
  take `ListingStatus` where they took `active: bool`:
  `listing_status(ListingStatus::Delisted)` for `listing_status(false)`.
  A custom provider changes its signature the same way (#1181).
- `FinanceError::is_retriable` is false for an `AuthenticationFailed`
  from any provider but Yahoo. A bad FMP, Massive, Alpha Vantage or FRED
  key, or an EDGAR User-Agent the SEC refuses, fails the same way on every
  attempt, so a retry loop built on `is_retriable` now returns it at once.
  Yahoo's stays retriable, since a new cookie and crumb handshake recovers
  its session. To keep retrying a rejected key, match
  `FinanceError::AuthenticationFailed { .. }` yourself (#1201).
- `ScreenerPeerGroup::UsFundLargeBlend` is removed. Yahoo lists the value
  but no equity matches it, so a screen on it was always empty (#1125).

**Backtesting and indicators**

- `RelativeVolume::period` is private; read it with `period()`. To use
  another period, build a new reference (#1171).
- `ParetoPoint::scores` and `OptimizationReport::convergence_curve` hold
  `ObjectiveScore` values (`Value`, `Unbounded` or `Undefined`) where they
  held `Option<f64>` and `f64`. `.value()` gives the `Option<f64>` and
  `.rank()` the ranked `f64`. `OptimizationReport::total_combinations` is
  removed: `results.len()` counts completed runs and `n_evaluations` every
  parameter set tried, and the new `insufficient_data` counts parameter
  sets skipped because the candles were too short for them (#1176).

**Results that change**

- A bar that opens through a trailing stop fills at the open, before an
  intrabar take-profit or stop-loss on the same bar. It filled at the later
  level (#1144, #1167).
- A portfolio order fills at its own symbol's next bar on the portfolio
  timeline. With symbols on different calendars, such as stocks and crypto
  or exchange holidays, it filled early and other symbols' bars saw the
  cash move. On one shared calendar nothing changes (#1162).
- `Ticker::chart` keeps `range: None` from a provider that cut the chart
  short, as Binance and Kraken do past their candle caps and Massive past
  one page, where it stamped the requested range on it. `Tickers::charts`
  already did. A custom `ChartProvider` returns `None` for the same signal
  (#1139).
- Several scale-ins on one bar each check the buying power left after the
  fills before them, so together they stay within `max_leverage` (#1168).
- A margin check marks a symbol whose close is zero, negative or NaN at its
  last valid close, where it could liquidate a healthy position (#1120).
- Warmup covers every reference a condition reads. A strategy that reads
  `relative_volume`, the Ichimoku lagging span or an `htf()` series, alone
  or inside arithmetic or `abs()`, without an explicit `.warmup(n)` starts
  trading once those have values, later than before (#1159, #1190).
- The backtesting ZigZag series places each pivot on the bar that confirms
  it and leaves out the swing in progress. `zigzag` itself returns the same
  points (#1151).
- `BayesianSearch` samples only the stepped values an `int_range` or
  `float_range` declares, as grid search does (#1191).
- A batch backtest adds the dividend diagnostic to each symbol whose
  dividends failed to load (#1141).
- `cmo` reads 0 on a window where one side has emptied, where rounding
  residue gave readings such as -100. `cmf` reads 0 and `vwma` `None` on a
  window with no volume. Coppock's warmup counts the longer of its two
  ROCs (#1138, #1169, #1189).
- Yahoo TTM ratios that set the quote's price, market cap or share count
  against statements are `None` when the listing trades in another currency
  than the company reports in, as with ADRs (TSM, BABA, NVO, SONY). Ratios
  built from the statements alone are unchanged (#1158).
- `Pretty` formats a value Yahoo's batch quotes or another provider sent
  only as a raw number as plain text (`"189.5"`) where it was `None`
  (#1157).
- Insider trades from EDGAR keep only filings about the requested issuer.
  A company that is an insider elsewhere got that issuer's trades as its
  own (#1133).
- EDGAR filing links point under the company's CIK, where an agent-filed
  filing linked under the agent's. `EdgarFiling` carries the CIK it was
  read for (#1155).
- EDGAR sections find item headings written with non-breaking spaces, so
  `risk_factors` and the 10-K and 8-K sections read the item instead of the
  table of contents. Exhibits named like `exhibit991.htm` are recognized,
  and an 8-K press release reads a text exhibit, never an image (#1160,
  #1196).
- 13F holdings come from the newest original `13F-HR`. A newer
  "new holdings" amendment listed only the positions it added (#1161).
- Massive options chains follow every page up to 10,000 contracts and
  error past that, where they returned the first 250. Contracts carry the
  session's volume, change and change percent, with `change` against the
  previous close (#1137, #1186).
- Massive economic series hold their full history, where they held the
  oldest 100 observations, and `inflation` is `None` where the
  year-over-year rate is missing instead of the CPI level (#1150).
- Massive crypto quotes fall back to the last trade when the day's close is
  zero. Streamed Massive prices keep `change`, `change_percent` and the day
  range in step with every price, and a zero low no longer sets the day low
  to 0 (#1194, #1195).
- An unknown Massive index or futures ticker is `SymbolNotFound`, an empty
  Alpha Vantage transcript is `SymbolNotFound`, and a Kraken chart window
  older than its 720 candles is `NotSupported`, where each answered `Ok`
  with nothing in it. Dispatch moves on to the next provider (#1145,
  #1148, #1197).
- Alpha Vantage transcripts carry their text, joined from the speaker
  entries, and bulk quotes carry their price, read from `close` (#1134,
  #1135).
- FMP insider trades carry the filing link from the `url` key (#1188).
- FRED release dates follow every page, so a window of more than 1000
  dates keeps the newest ones (#1146).
- S&P 500 changes keep every change on a day the table groups under one
  date (#1147).
- Senate PTRs come back newest first across all filers, where they were the
  alphabetically first filers' (#1185).
- An estimated earnings window is one calendar event, on its earliest date,
  where it was two (#1149). A monthly options expiration that a Friday
  holiday moves to Thursday is on the calendar (#1198).
- Yahoo search leaves out hits without a symbol, such as private
  companies, where one failed the whole search (#1174).
- `feeds::fetch` returns an error for a source that answers with a non-2xx
  status, where it returned an empty feed, and `fetch_all` skips it
  (#1183). When every source fails, `fetch_all` returns the first error,
  where it returned an empty list that read as no news. `NewsStream` still
  skips a failed source for that poll and keeps polling (#1200).
- A news, economic or options chain stream built with a zero poll interval
  fails `build()` with `InvalidParameter`, where its poll task panicked
  (#1187).
- `Batched` keeps the items after an error in a window and delivers them
  on the next polls (#1142). `close()` stops a stream that is between
  reconnect attempts (#1143). `NewsStream` no longer re-emits entries when
  its sources return more than 2000 per poll (#1184).
- A `Ticker` or `Tickers` built with `.client(handle)` serves filings and
  holiday calendars through EDGAR and the local calendar like other
  handles (#1140). A Yahoo provider reused on a new tokio runtime, or after
  its session was invalidated, gets a working session (#1152).

**REST, GraphQL and MCP**

- Each type change above applies to the matching field on all three
  surfaces: `cik` and `ciks` are `Int`, `companyProfile.marketCap`, the
  TTM ratio names (`priceToEarningsRatio`, `priceToFreeCashFlowRatio`,
  `debtToAssetsRatio`, `debtToEquityRatio`, `interestCoverageRatio`), and a
  similar symbol's `score` can be null.
- A press-release `limit` above 50 is a 400 on REST and a validation error
  on GraphQL and MCP (#1193).
- REST batch recommendations return 5 similar symbols per symbol by
  default, where they returned 10, and GraphQL `search` returns 10 quotes,
  where it returned 6. Pass `limit` or `quotes` to keep the old count
  (#1175).
- GraphQL charges every root field and ticker field that fetches from a
  provider, and each feed source, as an upstream fetch. A query that
  aliases about 180 such fields is rejected as too complex (#1154, #1170).

See `server/CHANGELOG.md` and `mcp/CHANGELOG.md` for the server and MCP
fixes.
<!-- /soothfast:notes -->

### 💥 Breaking changes

- error: Stop treating a rejected credential as retriable (#1201)
- Type PastQuarterlyReturns entries as QuarterlyReturn (#1182)
- Select listing status with the ListingStatus enum (#1181)
- Name the TTM ratios consistently (#1180)
- Count analyst ratings as i32 in RatingConsensus (#1179)
- Name CompanyProfile's market cap market_cap (#1178)
- Read every CIK as a number (#1177)
- backtesting: Report optimizer scores and counts without ambiguity (#1176)
- Report unknown insider roles as None (#1173)
- Make SimilarSymbol's score optional (#1172)
- backtesting: Make RelativeVolume's period read-only (#1171)

### 🐛 Fixes

- feeds: Return an error when every feed source fails (#1200)
- calendar: Keep a monthly expiration moved to Thursday by a holiday (#1198)
- alphavantage: Report a missing transcript as not found (#1197)
- edgar: Pick a text exhibit for an 8-K press release (#1196)
- massive: Read the crypto snapshot's last trade and skip a zero close (#1195)
- massive: Keep the streamed change and day range in step with prices (#1194)
- server: Cap press releases at 50 per request (#1193)
- server: Clip chart events to an absolute date window (#1192)
- backtesting: Sample only stepped values in BayesianSearch (#1191)
- backtesting: Carry operand warmup through arithmetic and abs refs (#1190)
- indicators: Size Coppock's warmup from the longer ROC (#1189)
- fmp: Read the insider filing link from the url key (#1188)
- streaming: Reject a zero poll interval instead of panicking the poll task (#1187)
- massive: Read the options snapshot's session fields by their full names (#1186)
- congress: Read the newest Senate PTRs instead of the first filers by name (#1185)
- streaming: Keep NewsStream from re-emitting entries the current poll returned (#1184)
- feeds: Fail a feed that answers with a non-2xx status (#1183)
- server: Give REST and GraphQL the same defaults (#1175)
- yahoo: Leave out search hits that have no symbol (#1174)
- server: Charge each ticker field and feed source as an upstream fetch (#1170)
- indicators: Read a CMF or VWMA window with no volume as empty (#1169)
- backtesting: Check each same-bar scale-in against the buying power left (#1168)
- backtesting: Fill a trailing stop gapped through before an intrabar stop-loss (#1167)
- mcp: Query batch charts and dividends as connections (#1166)
- backtesting: Fill portfolio orders when their symbol's next bar comes (#1162)
- edgar: Read 13F holdings from the latest original filing (#1161)
- edgar: Find section headings spaced with non-breaking spaces (#1160)
- backtesting: Count every reference a condition reads in warmup (#1159)
- yahoo: Leave out TTM ratios that mix listing and reporting currency (#1158)
- format: Show a raw-only value in the Pretty format (#1157)
- server: Return chart events and patterns that were requested (#1156)
- edgar: Link agent-filed filings under the company's CIK (#1155)
- server: Charge an upstream fetch on every GraphQL root field (#1154)
- server: Expose the quote fields GqlQuote dropped (#1153)
- yahoo: Resolve the session per call instead of pinning one client (#1152)
- backtesting: Show ZigZag pivots only once they are confirmed (#1151)
- massive: Read full economic series and keep inflation a rate (#1150)
- calendar: Emit one event for an estimated earnings window (#1149)
- kraken: Report chart ranges older than the candle cap as not supported (#1148)
- wikipedia: Keep S&P 500 changes that share a spanned date (#1147)
- fred: Follow every page of release dates (#1146)
- massive: Report unknown index and futures tickers as not found (#1145)
- backtesting: Fill a trailing stop gapped through at the open first (#1144)
- streaming: Stop reconnecting when closed during a backoff (#1143)
- streaming: Keep items that follow an error in a batch window (#1142)
- tickers: Report per-symbol dividend failures in batch backtests (#1141)
- providers: Add EDGAR and the local calendar to shared-client sets (#1140)
- ticker: Keep a provider's empty range on a cut-short chart (#1139)
- indicators: Reset CMO sums when their last bar leaves the window (#1138)
- massive: Follow every page of an options chain (#1137)
- mcp: Keep the chart interval when start is set (#1136)
- alphavantage: Read the bulk quote price from close (#1135)
- alphavantage: Read transcripts sent as speaker entries (#1134)
- edgar: Keep only insider trades in the requested issuer (#1133)
- server: Key batch financials apart from single-symbol financials (#1131)
- screener: Drop an empty peer group value (#1125)
- server: Spec nested lists as array or page (#1124)
- backtesting: Skip bad closes in margin calls (#1120)

### 📝 Documentation

- Bring the contributing guide up to date (#1203)

### 📦 Dependencies

- Bump soothfast to 0.16.0 (#1204)

### 🔧 Internal

- Publish every crate with trusted publishing only (#1202)
- Run soothfast tests on the desktop pool (#1163)
- Pin the rustdoc toolchain for SDK publish (#1128)
- Accept named probe drift from a manual run (#1119)

## [4.0.0-rc.1] - 2026-12-18

<!-- soothfast:notes -->
### 📖 Overview

The library is split into a facade and 25 crates under `crates/`:
`finance-query-types`, `finance-query-base`, `finance-query-backtesting`,
`finance-query-derive` and one crate per provider, Yahoo, EDGAR and FRED
included. `finance-query` re-exports them, so a dependency on
`finance-query` alone still works. The provider traits are a public
contract: implement `ProviderCore` and the capability traits you serve,
register the adapter with `Providers::builder().with_adapter(..)`, and it
routes like a built-in provider. Every provider feature and module is named
after its provider: Polygon.io is `massive`, its current name, and `crypto`
and `defi` are `coingecko` and `defillama`. Serialized JSON uses camelCase
field names on every model. DataFrames are reworked so a frame
means the same thing whichever provider or feature set produced it: time
columns are typed, closed sets are `Enum` columns, per-symbol frames carry a
`symbol` key, and statement metrics use one snake_case vocabulary. Units
follow one rule: a name containing `pct` or `percent` holds percent points
(`15.0` is 15%), and a name without it holds a fraction. Volumes are `f64`
everywhere, streaming prices are `f64`, and backtest outputs are fractions
with renamed fields. The custom screener is built from typed fields and
filters, and an indicator and its outputs carry one name in the library,
JSON and frames. Polars moves to 0.55. REST, GraphQL and MCP follow the
library names.

### ⬆️ Upgrade notes

Most changes are compile errors or renamed columns, so the compiler or a
failing column lookup finds them. The value changes that do not fail to
compile are the percent and fraction ones, the spelling of some serialized
values, and a few indicator arguments and defaults. Each is named below;
check those by hand.

**Crates and build**

- Keep depending on `finance-query` alone. A crate that depended on
  `finance-query-derive` directly keeps the same package name. The other 24
  crates, including `finance-query-types` and `finance-query-backtesting`,
  are new on crates.io and are not meant to be depended on directly.
- Three features are renamed, and the modules follow (#989, #990):

| 3.4 | 4.0 |
|---|---|
| feature `polygon`, `finance_query::polygon`, `Provider::Polygon` | `massive`, `finance_query::massive`, `Provider::Massive` |
| feature `crypto`, `finance_query::crypto` | `coingecko`, `finance_query::coingecko` |
| feature `defi`, `finance_query::defi` | `defillama`, `finance_query::defillama` |

  `polygon` remains as an alias of the `massive` feature; `crypto` and
  `defi` are removed. The provider id serializes as `massive`, and
  `"polygon"` is still read on input. The key is read from
  `MASSIVE_API_KEY`, then `POLYGON_API_KEY`. The routed crypto handle (`Providers::crypto()`,
  `Capability::CRYPTO`, `CryptoQuote`) keeps its name.
- The MCP server moved from `finance-query-mcp/` to `mcp/`. A local `.env`
  for it now lives at `mcp/.env`.
- polars is re-exported, so a project that depends on polars directly moves
  to 0.55 (`polars = { version = "0.55", ... }`). A lazy `collect()` now
  works inside `#[tokio::main]` because the `streaming` feature is on; on a
  `current_thread` runtime such as `#[tokio::test]`, run it in
  `spawn_blocking` (#772).
- Every crate declares `rust-version = "1.99"`, so a build needs Rust 1.99
  or newer (#1043).
- Provider-specific functions left the crate root for their provider's
  module, and provider setup takes one options value (#986, #1031):

| 3.4 | 4.0 |
|---|---|
| `finance_query::analyst_estimates(symbol, period)` | `finance_query::fmp::analyst_estimates(symbol, frequency, limit)`, where `limit` of 0 is `InvalidParameter` (#1092) |
| `finance_query::analyst_recommendations` | `finance_query::fmp::analyst_recommendations` |
| `finance_query::insider_trading(symbol, limit)` | `providers.filings(symbol).insider_trades(limit)` on a set that routes `Capability::FILINGS` to `Provider::Fmp` (#1092) |
| `finance_query::earnings_calendar()`, `ipo_calendar()` | `finance_query::alphavantage::earnings_calendar(EarningsHorizon)`, `alphavantage::ipo_calendar()`; `EarningsHorizon::default()` is three months (#1087) |
| `finance_query::symbol_sentiment(symbol)` | `ticker.symbol_sentiment()` |
| `edgar::init_with_config(email, app, timeout)`, `edgar::init_with_rate(..)` | `edgar::init_with(EdgarOptions::new(email).app_name(app).timeout(timeout))` |
| `init_with_timeout(key, timeout)` in `fmp`, `polygon`, `alphavantage` and `fred` | `init_with(key, InitOptions::new().timeout(timeout))` in `fmp`, `massive`, `alphavantage` and `fred` |
| `finance_query::InsiderTransaction`, the FMP type | removed; `insider_trades` returns `InsiderTrade` (#1092) |

- More entry points are renamed or take a typed argument (#1031):

| 3.4 | 4.0 |
|---|---|
| `finance::earnings_transcript`, `finance::earnings_transcripts` | `finance::yahoo_transcript`, `finance::yahoo_transcripts`, whose `limit` is `Option<u32>` |
| `Tickers::spark` | `Tickers::sparks` |
| `finance::industry("semiconductors")` | `finance::industry(Industry::Semiconductors)` |
| `edgar::search(query, forms, start_date, end_date, from, size)` | `edgar::search(query, &FilingSearchFilters::default().forms(["10-K"]).from("2024-01-01".parse()?))`, where `from` and `to` take a `NaiveDate`, with `offset` and `limit` for `from` and `size` |
| `Filings::search(query, filters)`, `search_all(query, filters)` | the same with `&filters` |

- These model types a provider module re-exported are at the crate root
  only. Use `finance_query::GlobalCryptoStats` and `TrendingCoin` where the
  `crypto` module had them, `News` for `gdelt::News`, `CommitmentsOfTraders`
  and `CotObservation` for the `cftc` paths, `ProtocolTvl` and `TvlPoint`
  for the `defi` paths, `MacroObservation` and `ReleaseDate` for the `fred`
  paths, and `QuoteType` for `streaming::QuoteType`.
  `streaming::StreamResult` is removed; `subscribe()` and `build()` return
  `finance_query::Result` (#1031).
- Four types moved the other way, off the crate root and `finance` to the
  provider module that serves them, and are there only:
  `fmp::AnalystEstimate` and `fmp::AnalystRecommendation`,
  `alphavantage::EarningsCalendarEntry` and
  `alphavantage::IpoCalendarEntry` (#986).

- `Providers::from_set`, `provider_set`, `ProviderSet`, `Routes` and
  `Route` are hidden and carry no semver guarantee, and
  `from_set_with_lang` is removed. Build with `Providers::builder()` and
  its `route`, `route_with` and `with_adapter` methods, and read health
  from `Providers::health` (#982, #1112).
- Connection settings belong to one place. A `Ticker` or `Tickers`
  builder from `providers.ticker(..)` or `providers.tickers(..)`, or one
  given `.client(handle)`, fails `build()` with `InvalidParameter` naming
  the setter when `.region()`, `.lang()`, `.region_code()`, `.timeout()` or
  `.proxy()` is also called, and naming `client` when a provider set and a
  client are both given. 3.4 built a handle that ignored the setter. Set
  them on `Providers::builder()` instead (#1104, #1112):

```rust
// 3.4
let ticker = providers.ticker("AAPL").timeout(Duration::from_secs(5)).build().await?;

// 4.0
let providers = Providers::builder().timeout(Duration::from_secs(5)).build().await?;
let ticker = providers.ticker("AAPL").build().await?;
```

- A missing FMP, Massive or Alpha Vantage key, or a missing EDGAR contact
  email, is `FinanceError::ProviderNotConfigured`, naming the provider and
  its environment variable, where it was `InvalidParameter`. A builder
  that routes one of these providers with no key fails `build()` with it.
  An empty key passed to `init` stays `InvalidParameter` (#1110).
- `RetryPolicy::new(0)` fails `Providers::builder().build()` with
  `InvalidParameter` (#1095).

**Constructing models**

- Build `#[non_exhaustive]` models with `finance_query::init!`, which takes
  struct-literal syntax and works from any crate. It requires every field,
  like a struct literal; write `..Default::default()` or another base to
  leave fields out (#806, #812).

```rust
let q = init!(ForexQuote { symbol, bid, ..Default::default() });
```

- More models are `#[non_exhaustive]`: 67 response structs in the corporate,
  fundamentals, discovery, options and market models (`Options`,
  `ScreenerQuote`, `FinancialStatement` and the earnings, holder, filing and
  transcript types among them), `IndicatorsSummary` with its ten `*Data`
  structs, `IndicatorError`, and `PriceUpdate`. Replace a struct literal
  with `init!`. `IndicatorsSummary` and the `*Data` structs take the base
  form, `init!(MacdData { line, ..Default::default() })` (#950, #951).
- `Interval`, `TimeRange`, `Frequency`, `StatementType`, `ValueFormat` and
  the nine indicator result structs (`MacdResult`, `BollingerBandsResult`
  and the rest) are `#[non_exhaustive]` too: add a wildcard arm to a
  `match`, and get indicator results from the indicator functions (#985).
- `FormattedValue` is `#[non_exhaustive]`: build one with
  `FormattedValue::new(raw)`. `EdgarFiling::new` is removed; build an
  `EdgarFiling` with `init!` (#1031).
- Four `Operation` variants are renamed: `IndicesQuote` and
  `CommoditiesQuote` are `IndexQuote` and `CommodityQuote`,
  `GradingHistory` is `GradingActions` and `Recommendations` is
  `SimilarSymbols`. A set whose `ECONOMIC` route returns release dates from
  a provider other than FRED now uses that provider's dates (#807, #986).

- Enums an upstream can extend are `#[non_exhaustive]`:
  `QuoteType`, `streaming::MarketHoursType`, `LookupType`,
  `StreamCommand`, `EnsembleMode` and `ScreenerQuoteType`. A `match` on one
  needs a wildcard arm (#956).

**Types**

- `Candle.volume` and `StrategyContext::volume()` are `f64`, as are volume,
  open interest and bid/ask size on `Price`, `SummaryDetail`, `Quote`,
  `ScreenerQuote`, `ChartMeta`, `OptionContract` and `FuturesQuote`. Sum
  into an `f64`. JSON volume serializes as `1234.0`, and the GraphQL
  `volume` fields are `Float` (#808, #904).
- `PriceUpdate` price fields and `AlertEvent.previous_price` are `f64`.
  Yahoo's `f32` values are widened by their shortest decimal form, so
  `189.98` stays `189.98` (#740).
- `FormattedValue.fmt` and `long_fmt` are `Option<Box<str>>`. Read them with
  `value.fmt.as_deref()` (#751).
- The `QuoteSummaryResponse` modules are `Option<Box<T>>`. Read them with
  `response.price.as_deref()`; a `match` on `Some(price)` binds a `Box`
  (#904).
- Eight `summaryDetail` fields that were `serde_json::Value` are `f64`, and
  four date fields on `SummaryDetail` and `DefaultKeyStatistics` are typed.
  With `Raw` or `Pretty` formatting those four serialize as a bare integer or
  the `fmt` string, not Yahoo's `{raw, fmt}` object. `QuarterlyEarnings`
  `difference` and `surprise_percent` are `f64` (#762, #904).
- The `DefaultKeyStatistics` fields that were `serde_json::Value` are
  `f64`, and its two Morningstar ratings are `i64`.
  `TopHoldings.bond_holdings` is `Option<BondHoldings>`. Fields Yahoo never
  fills are removed: `funding_to_date`, `latest_amount_raised`,
  `latest_implied_valuation` and `total_funding_rounds` on
  `DefaultKeyStatistics`, `algorithm` and `coin_market_cap_link` on
  `SummaryDetail`, `company_officers` and `executive_team` on
  `SummaryProfile`, and `projection_values` and `projection_values_cat` on
  the fund fee structs (#1031).
- `ChartMeta.data_granularity` and `Spark.interval` are `Option<Interval>`,
  and `range` on both is `Option<TimeRange>`, where they were strings.
  `EconomicSeriesMatch.frequency` is `Option<SeriesFrequency>`.
  `MarketTime.status` is a `MarketState`, so its JSON reads `REGULAR` or
  `CLOSED` where it read `open` or `closed` (#1031).
- `FinancialStatement.statement_type` and `frequency` are the `StatementType`
  and `Frequency` enums, not `String`; compare with
  `StatementType::Income` (#903).
- Batch response fields and `BatchQuotesAs` are `finance_query::SymbolMap`
  in the order the symbols were requested, instead of `HashMap`. Its
  `remove` keeps the order. `FinancialStatement.statement`,
  `CompanyFacts` maps and backtest `by_year` and `by_month` are `BTreeMap`.
  `PortfolioResult.symbols` and `AllocationSnapshot.positions` are
  `IndexMap` (#745, #903).
- `BatchQuotesResponse` is an alias of `BatchQuotesAs<Both>`, the struct
  `Tickers::quotes_as::<F>()` returns for any format (#1102).
- `Market::grouped_daily`, `crypto_grouped_daily` and `forex_grouped_daily`
  return `GroupedBars`, which derefs to the old `Vec<(String, Candle)>` and
  adds `to_dataframe()` (#900).
- `TreasuryYield.date` is a `NaiveDate` that serializes as `YYYY-MM-DD`,
  and `fred::treasury_yields` returns rows oldest first, so the latest row
  is `yields.last()`. REST follows the library; GraphQL and MCP stay newest
  first (#759).
- The two 52-week change fields on `Quote` and `DefaultKeyStatistics` are
  `fifty_two_week_change_percent` and `sp500_fifty_two_week_change_percent`,
  in percent points (#904).

- The screener enum `QuoteType` is `ScreenerQuoteType`, so it no longer
  shares a name with the `QuoteType` of quotes and streams. It serializes in
  lowercase, `equity` and `mutualfund`, where it wrote `EQUITY` and
  `MUTUALFUND`, and reads every spelling its `FromStr` accepts (#956, #1038).
- `finance::Period` is removed. `fmp::analyst_estimates` takes `Frequency`:
  `Period::Quarter` becomes `Frequency::Quarterly` (#956).
- Fields that carried Yahoo's auto-cased names use the names their frame
  columns already had. REST, GraphQL and MCP keys are the camelCase forms
  (`averageDailyVolume10d`, `gmtOffsetMs`, `sectorDisplay`), with no
  aliases on output; Yahoo's keys are still read on input (#957):

| 3.4 | 4.0 |
|---|---|
| `average_daily_volume10_day`, `average_daily_volume3_month` | `average_daily_volume_10d`, `average_daily_volume_3m` |
| `average_volume10days` | `average_volume_10d` |
| `price_to_sales_trailing12_months` | `price_to_sales_ttm` |
| `gmt_off_set_milliseconds` | `gmt_offset_ms` |
| `first_trade_date_epoch_utc` | `first_trade_date` |
| `sector_disp`, `industry_disp`, `exch_disp`, `type_disp` | `sector_display`, `industry_display`, `exchange_display`, `type_display` |
| `address1`, `address2`, `address3` | `address_line1`, `address_line2`, `address_line3` |
| `volume24_hr`, `beta3_year` | `volume_24h`, `beta_3y` |
| `governance_epoch_date`, `compensation_as_of_epoch_date`, `epoch_grade_date` | `governance_date`, `compensation_as_of_date`, `grade_date` |
| `up_last7days`, `up_last30days`, `down_last7_days`, `down_last30days`, `down_last90days` | `up_last_7d`, `up_last_30d`, `down_last_7d`, `down_last_30d`, `down_last_90d` |

- `quote_type`, `market_state` and `recommendation_key` are the enums
  `QuoteType`, `MarketState` and `RecommendationKey` where they were
  strings, on `Quote`, `Price`, `QuoteTypeData`, `FinancialData`,
  `MarketSummaryQuote` and the search, lookup and screener quotes. Compare
  with `Some(QuoteType::Etf)`, and use `as_str()` for Yahoo's text. A value
  the library does not know reads as `Unknown`. The frame columns are
  `Enum` columns with lowercase values (`mutual_fund`, `strong_buy`).
  Streams use the same type, so stream JSON now spells `MUTUALFUND`,
  `MONEYMARKET`, `ALTSYMBOL` and `ECNQUOTE` without the underscore, as REST
  does (#960).

- `FromStr` on the library's enums returns `ParseEnumError`, which names
  the enum and the rejected input, where the error was `()`. `QuoteType`,
  `MarketHoursType` and `OptionType` no longer implement `From<i32>`
  (#985).
- There is one `AssetClass`. `AssetClass::Fx` is `AssetClass::Forex`, and
  it reads `"forex"` where it read `"fx"` in JSON, `as_str` and frames
  (#985).
- More closed sets are enums where they were `Option<String>`; JSON keeps
  the filed spelling (#988):

| Field | 4.0 type |
|---|---|
| `InsiderTrade.transaction_code`, `acquired_disposed` | `TransactionCode`, `AcquiredDisposed` |
| `InstitutionalHolding.share_type`, `put_call` | `ShareType`, `OptionType` |
| `CongressionalTrade.trade_type` | `TradeType` |
| `EconomicSeries.frequency` | `SeriesFrequency` (Alpha Vantage's `annual` reads `Annual`) |
| `TreasuryAuction.security_type`, `UpcomingAuction.security_type` | `TreasurySecurityType` |
| `MarketSnapshot.market_status` | `market_state: Option<MarketState>` |

- `TreasuryAuctionQuery::security_type(&str)` is
  `security_types([TreasurySecurityType::Bill])`. `TreasuryAuction.int_rate`
  is `interest_rate`, and `offering_amt` is `offering_amount` on both
  auction types (#988).
- `CoinQuote` renames `current_price`, `price_change_percentage_24h` and
  `total_volume` to `price`, `change_percent_24h` and `volume_24h`.
  `GlobalCryptoStats.market_cap_change_percentage_24h_usd` is
  `market_cap_change_percent_24h_usd` (#988).
- Share counts are `Option<i64>`: `ShareFloat.float_shares` and
  `shares_outstanding` (was `outstanding_shares`), and
  `SymbolDetails.shares_outstanding` (#988).
- Massive bar and forex quote timestamps are epoch seconds, like every
  other provider's, where they were milliseconds. Stream timestamps stay
  milliseconds (#737).
- Percent fields are spelled `*_percent`. The JSON keys follow, as in
  `heldPercent` and `changePercent1d`; `pctHeld`, `pctChange`,
  `ytdReturnPct`, `fiveYrAvgReturnPct` and `surprisePct` are still read on
  input (#1031):

| 3.4 | 4.0 |
|---|---|
| `pct_held`, `pct_change` on institution and fund owners | `held_percent`, `change_percent` |
| `ytd_return_pct`, `five_yr_avg_return_pct` on fund and equity performance | `ytd_return_percent`, `five_yr_avg_return_percent` |
| `QuarterlyEarnings.surprise_pct` | `surprise_percent` |
| `ProtocolTvl.change_1d_percent`, `change_7d_percent` | `change_percent_1d`, `change_percent_7d` |
| `OptionContract.percent_change` | `change_percent` |

- `SortType` is removed. `SortOrder::Ascending` and `SortOrder::Descending`
  replace `Asc` and `Desc`, and serialize as `asc` and `desc` where they
  were `ASC` and `DESC` (#1016, #1031).
- `StockListingRequest::new` takes a `ListingStatus`, `Active` or
  `Delisted`, where it took `active: bool`, and the `active()` getter is
  `status()`. `StockBarsRequest` and `StockListingRequest` keep their
  `with_*` setters and plain getters, and their fields are private, so
  build them with `new`; neither implements `Serialize` (#993).
  `LookupOptions` and `SearchOptions` fields are private and write-only:
  set them with the builder methods (#1031, #1081).
- `ProviderPage.request_id`, `query_count`, `reported_symbol` and
  `adjusted` move to `page.metadata`, an `Option<PageMetadata>` that only
  providers reporting them fill. In JSON they sit under `metadata`, and a
  page stored with the flat keys reads back with `metadata: None` (#1081).
- `Discovery::delisted_stocks_page_at` and
  `DiscoveryProvider::fetch_delisted_stocks_page_at` take `(limit, page)`
  where they took `(page, limit)`. Both are `u32`, so a 3.4 call compiles
  and asks for the wrong page: exchange the arguments (#1081).
- `Provider::custom` with a built-in id or alias, such as `"fmp"` or
  `"polygon"`, is rejected by `ProvidersBuilder::build`. Pick an id no
  built-in provider uses (#1081).
- `SearchResults::from_json` and `LookupResults::from_json` are removed.
  They parsed Yahoo's response envelope, not the JSON these types
  serialize to; use `serde_json::from_value` for the latter (#1081).
- Three more string fields are enums, and their frame columns are `Enum`
  columns (#1041):

| 3.4 | 4.0 |
|---|---|
| `SymbolSentiment.label: Option<String>` | `Option<SentimentLabel>`; Massive labels read `Bullish`, `Bearish` and `Neutral` where they read `positive`, `negative` and `neutral` |
| `ChartMeta.instrument_type: Option<String>` | `Option<QuoteType>`; a type Yahoo adds later reads `QuoteType::Unknown`, `"UNKNOWN"` in JSON |
| `EarningsTranscript.quarter: Option<String>` | `Option<FiscalQuarter>`; JSON stays `"Q1"` to `"Q4"`, and a quarter outside that range is `null` |
| `Ticker::earnings_transcript(Some("Q4"), year)`, `finance::yahoo_transcript(symbol, Some("Q4"), year)` | the same with `Some(FiscalQuarter::Q4)` |

  A custom provider's `CorporateProvider::fetch_earnings_transcript` takes
  `Option<FiscalQuarter>` as well.
- `CalendarDetail` variants are `#[non_exhaustive]`. Build one with
  `init!(<CalendarDetail>::Economic { actual, ..CalendarDetail::economic() })`,
  or `earnings()`, `ipo()`, `dividend()`, `split()` and `market_holiday()`
  for the other variants, and add `..` to a pattern. `Economic.change_percentage` is
  `change_percent`: JSON `changePercent`, frame column `change_percent`
  (#1041).
- `CalendarDetail::MarketHoliday.status` held two things in one string and
  is now two typed fields. A holiday entry's `status` is
  `Option<HolidayStatus>`, `CLOSED` or `EARLY_CLOSE` in JSON where it read
  `closed` or `early-close`. A live market status entry leaves `status`
  empty and fills the new `market_state: Option<MarketState>`, so Yahoo's
  `REGULAR` moves from `status` to `marketState` and Alpha Vantage's `open`
  and `closed` read `REGULAR` and `CLOSED` there. The frame has an `Enum`
  column for each (#1047):

```rust
// 3.4
let early = status.as_deref() == Some("early-close");
let open = status.as_deref() == Some("open");

// 4.0
let early = *status == Some(HolidayStatus::EarlyClose);
let open = *market_state == Some(MarketState::Regular);
```

- `FeedEntry.url` is `link`, and `published`, an RFC 3339 string, is
  `published_at: Option<i64>` in epoch seconds. JSON reads `link` and
  `publishedAt`, a number, and the frame columns are `link` and
  `published_at` (#1041).
- Asset-class news moved to the market handle: `CryptoCoin::news(limit)` is
  `Market::crypto_news(limit)` and `ForexPair::news(limit)` is
  `Market::forex_news(limit)`, as in
  `providers.market().crypto_news(10)` (#1041).
- `OptionType` and `AssetClass` are at the crate root where they were under
  `streaming`, and `LookupOptions`, `LookupType` and `SearchOptions` are at
  the root where they were under `finance` (#1041).

- The raw Yahoo transcript types are gone: `Transcript`,
  `TranscriptWithMeta`, `TranscriptContent`, `TranscriptData`,
  `TranscriptMetadata`, `SpeakerMapping`, `SpeakerData`, `Paragraph`,
  `Sentence` and `Word`. `finance::yahoo_transcript` returns
  `EarningsTranscript` and `finance::yahoo_transcripts` a
  `Vec<EarningsTranscript>`, the type `Ticker::earnings_transcript` already
  returned. `EarningsTranscript` gains `title`, `url` and `paragraphs`, a
  `Vec<TranscriptParagraph>` with `speaker`, `role`, `company`, `start`,
  `end`, `text` and `sentiment`. Each paragraph names its speaker, so the
  speaker mapping and its integer indices are not needed. Sentence and word
  timing, the Yahoo ids and `s3_url` have no replacement.
  `overall_sentiment` is on `EarningsTranscript` (#1062):

```rust
// 3.4
let t = finance::earnings_transcript("AAPL", None, None).await?;
println!("{} {}", t.quarter(), t.year());
for (p, name) in t.paragraphs_with_speakers() { /* ... */ }

// 4.0
let t = finance::yahoo_transcript("AAPL", None, None).await?;
println!("{:?} {:?}", t.quarter, t.year);
for p in &t.paragraphs { /* p.speaker: Option<String> */ }
```

- A few names now match their siblings (#1058):

| 3.4 | 4.0 |
|---|---|
| `Ticker::key_stats()` | `default_key_statistics()` |
| `Ticker::major_holders()` | `major_holders_breakdown()` |
| `Ticker::share_purchase_activity()` | `net_share_purchase_activity()` |
| `Ticker::grading_history()` | `upgrade_downgrade_history()` |
| `News.img`, JSON and frame column `img` | `image` |
| `MarketSnapshot.last_price`, JSON `lastPrice` | `price` |
| `CryptoQuote.change_24h`, `change_percent_24h`, JSON `change24h`, `changePercent24h` | `change`, `change_percent`, JSON `change`, `changePercent`; still the trailing 24 hours |
| `risk::win_loss_stats(..)` returning `(f64, f64, f64)` | `WinLossStats { win_rate, avg_win_percent, avg_loss_percent }` |

  `CoinQuote` keeps `change_percent_24h`.
- Translation is requested, not implied. On 3.4 with the `translation`
  feature on, `.lang("fr")` on a `Ticker` or `Tickers` builder translated
  text fields. `.lang(..)` is now only the language hint sent to the
  provider, and `.translate_to(Lang::parse("fr")?)` asks for translation.
  Enabling the feature alone translates nothing, and an unknown tag passed
  to `.lang(..)` no longer fails `build()`. The hosted quote and news
  endpoints still translate on `lang` (#1078):

```rust
// 3.4
let ticker = Ticker::builder("AAPL").lang("fr").build().await?;

// 4.0
let ticker = Ticker::builder("AAPL")
    .translate_to(Lang::parse("fr")?)
    .build()
    .await?;
```

- `Ticker::calendar` and `Tickers::calendar` take an end date,
  `until: NaiveDate`, where they took a `TimeRange`. The window runs from
  the start of the current UTC day through the end of `until`. Yesterday
  in UTC is read as today, and an earlier date is `InvalidParameter`.
  `Tickers::calendar` returns `BatchCalendarResponse` with `events` per
  symbol, the shared `economic` events and per-symbol `errors`, where it
  returned one flat list and dropped a symbol that failed. REST
  `/v2/calendar` and GraphQL `calendar` are unchanged (#1078).

- Similar symbols are named after what they return. REST, GraphQL and MCP
  names are unchanged (#1104, #1115):

| 3.4 | 4.0 |
|---|---|
| `Ticker::recommendations(limit)` | `Ticker::similar_symbols(limit)`, returning `Recommendation` |
| `Tickers::recommendations(limit)` | `Tickers::similar_symbols(limit)`, returning `BatchRecommendationsResponse` |
| `Quote::week_52_range()` | `Quote::fifty_two_week_range()` |

- `Tickers::backtest` returns `BatchBacktestResponse` with the run in
  `result` and the symbols whose chart failed in `errors`, where it
  returned the `PortfolioResult` and left those symbols out silently.
  `TickersBuilder::build` with `max_concurrency(0)` is `InvalidParameter`
  where it ran with 1 (#1102):

```rust
// 3.4
let result = tickers.backtest(interval, range, None, factory).await?;
let ret = result.portfolio_metrics.total_return;

// 4.0
let response = tickers.backtest(interval, range, None, factory).await?;
let ret = response.result.portfolio_metrics.total_return;
```

- EDGAR submissions list one filing per row. `EdgarFilings::recent` is a
  `Vec<EdgarFiling>` where it was an `Option<EdgarFilingRecent>` of
  parallel columns, and `EdgarFilingRecent` and `to_filings()` are
  removed. On `EdgarFiling`, `size` is `Option<u64>` and
  `primary_document` and `primary_doc_description` are `Option<String>`.
  The two `insider_transaction_for_*_exists` flags on `EdgarSubmissions`
  are `Option<bool>` where they were `Option<u8>`. In JSON
  `filings.recent` is an array of filing objects (#1080):

```rust
// 3.4
for i in 0..recent.accession_number.len() {
    println!("{} {}", recent.form[i], recent.filing_date[i]);
}

// 4.0
for filing in &submissions.filings.unwrap().recent {
    println!("{} {:?}", filing.form, filing.filing_date);
}
```

- CIKs are numbers. `FilingSearchFilters::cik` takes a `u64`, and
  `EdgarSubmissions.cik`, `ProviderFiling.cik`, `InsiderTrade.insider_cik`,
  `ExecutiveCompensation.cik` and `EmployeeCount.cik` are `Option<u64>`,
  JSON numbers where they were strings. `edgar::search` returns
  `FilingSearchResults { hits, total }`; `EdgarSearchResults`,
  `EdgarSearchHitsContainer`, `EdgarSearchHit`, `EdgarSearchSource` and
  `EdgarSearchTotal` are removed. EDGAR `FilingSection.section` keys are
  `risk_factors` and `mdna` where they were `item_1a` and `item_7`
  (#1094):

```rust
// 3.4
let results = edgar::search("iphone", &FilingSearchFilters::default().cik("320193")).await?;
if let Some(hits) = &results.hits {
    for hit in &hits.hits { /* hit._source */ }
}

// 4.0
let results = edgar::search("iphone", &FilingSearchFilters::default().cik(320193)).await?;
for hit in &results.hits { /* hit.form */ }
```

- `News.source` and `News.image` are `Option<String>`.
  `ReleaseDate.release_id` is an `i64` like `EconomicRelease::id` (#1080).
- Quote, options and chart models drop what never held data and settle
  sibling names (#1084):

| 3.4 | 4.0 |
|---|---|
| `FinancialStatement.statement`, inner maps keyed by `String` | keyed by `NaiveDate`; JSON unchanged |
| `ChartEvents.dividends`, `splits`, `capital_gains` maps | private; use `to_dividends()`, `to_splits()` and `to_capital_gains()`, sorted |
| `DefaultKeyStatistics.total_assets: Option<FormattedValue<f64>>` | `Option<FormattedValue<i64>>`, as on `SummaryDetail` and `Quote` |
| `AnalystEstimate.number_analyst_estimated_revenue` | `number_analysts_estimated_revenue` |
| `OptionContract.contract_size` | removed |
| `Quote.income_statement_history`, `balance_sheet_history`, `cashflow_statement_history` and their `_quarterly` forms, always `None` | removed; use `ticker.financials(..)` |
| `OptionsQuote`, `CikEntry` | removed; no function returned them |

- `MarketSummaryQuote.spark` and `SparkData` are removed; the field was
  always empty. `SearchQuote` drops `is_yahoo_finance`,
  `disp_sec_ind_flag`, `score`, `index` and `name_change_date`, which
  Yahoo stamps with the current day on every hit (#1102).
- `CryptoQuote.name` is `Option<String>`: `None` where a provider has no
  name, where 3.4 held `""`, the pair id or the ticker.
  `coingecko::coins(vs_currency, limit)` takes a `u32` and rejects 0 and
  values above 250 (#1093).
- Treasury auction fields are spelled out, in Rust, JSON, GraphQL and MCP,
  and every rate field is in percent points (#1095):

| 3.4 | 4.0 |
|---|---|
| `high_discnt_rate`, JSON `highDiscntRate` | `high_discount_rate`, `highDiscountRate` |
| `comp_accepted`, `noncomp_accepted` | `competitive_accepted`, `noncompetitive_accepted` |
| `soma_accepted` | `federal_reserve_accepted` |

- More fields are renamed or optional (#1095):

| 3.4 | 4.0 |
|---|---|
| `IndexConstituentChange.symbol`, `removed_ticker` | `added_symbol`, `removed_symbol`; JSON `addedSymbol`, `removedSymbol` |
| `CommitmentsOfTraders.market_and_exchange_name`, `cftc_contract_market_code: String` | `Option<String>` |
| `futures(sym).commitments_of_traders()`, `cftc::commitments_of_traders(sym)` | the same with a `range: Option<(NaiveDate, NaiveDate)>` argument; pass `None` for the 3.4 behaviour |
| `Exchange.suffix: String`, `"N/A"` when there is none | `Option<String>` |

  `TreasurySecurityType` gains `Tips` and `Frn`, and `CongressionalTrade`
  gains `chamber: Option<Chamber>`. A custom provider's
  `FuturesProvider::fetch_commitments_of_traders` takes the range too.
- Calendar events carry typed ids and closed sets (#1106):

| 3.4 | 4.0 |
|---|---|
| `EventKind::EconomicRelease { name, series_id: String }`, JSON `seriesId` `"10"` | `{ name, release_id: i64 }`, JSON `releaseId` `10`, frame column `release_id` |
| `EventKind::Earnings.is_estimate: bool`, always `true` | `Option<bool>`, Yahoo's flag |
| `CalendarDetail::Earnings.time: Option<String>`, `"amc"` | `Option<EarningsTime>`: `BeforeOpen`, `AfterClose`, `DuringMarket` or `Unknown` |
| `CalendarDetail::Ipo.actions: Option<String>` | `Option<IpoDealStatus>`: `Filed`, `Expected`, `Priced`, `Withdrawn` or `Unknown`; JSON lowercase |

```rust
// 3.4
if let CalendarDetail::Earnings { time, .. } = entry.detail {
    let after_close = time.as_deref() == Some("amc");
}

// 4.0
if let CalendarDetail::Earnings { time, .. } = entry.detail {
    let after_close = time == Some(EarningsTime::AfterClose);
}
```

  The `MarketCalendarEntry` frame types `time_of_day` and `actions` as
  `Enum` columns. A quote's earnings calendar gains
  `is_earnings_date_estimate`. A calendar event whose timestamp has no
  calendar day is left out where it was dated 1970-01-01, and Massive
  holiday `open` and `close` are local `HH:MM` like Yahoo's.

**Dates**

- A calendar date is a `chrono::NaiveDate`, re-exported as
  `finance_query::NaiveDate`. It was a `YYYY-MM-DD` string in most places
  and epoch seconds for option expirations. An instant, such as a quote
  time or a candle timestamp, is still `i64` epoch seconds. Parameters
  that took a date now take one (#1061):

| Item | 3.4 | 4.0 |
|---|---|---|
| `Ticker::options`, `Tickers::options` | `date: Option<i64>` | `Option<NaiveDate>` |
| `Market::grouped_daily`, `crypto_grouped_daily`, `forex_grouped_daily` | `date: &str` | `NaiveDate` |
| `Discovery::details_at`, `EconomicIndicator::as_of` | `date: &str` | `NaiveDate` |
| `StockBarsRequest::new`, and its `from()` and `to()` getters | `&str` | `NaiveDate` |
| `StockListingRequest::new` | `(&str, bool) -> Result<Self>` | `(NaiveDate, ListingStatus) -> Self` |
| `StockListingRequest::as_of` | `&str` | `NaiveDate` |
| `FilingSearchFilters::from`, `to` | `impl Into<String>` | `NaiveDate` |
| `FilingSearchFilters::start_date`, `end_date` | `Option<String>` | `Option<NaiveDate>` |

```rust
// 3.4
let vintage = gdp.as_of("2020-06-30").await?;
// 4.0
let vintage = gdp.as_of("2020-06-30".parse()?).await?;
```

  A custom provider updates the same parameters on
  `OptionsProvider::fetch_options`, `ChartProvider::fetch_grouped_daily`,
  `fetch_crypto_grouped_daily` and `fetch_forex_grouped_daily`,
  `DiscoveryProvider::fetch_symbol_details_at` and
  `EconomicProvider::fetch_economic_series_as_of`. `chart_range` still
  takes epoch seconds.

- Date fields on the models are `NaiveDate`, `Option<NaiveDate>` where a
  provider can leave the date out, and DataFrame date columns as before.
  A date serializes as `YYYY-MM-DD`, as it did, and an option expiration
  does too where it was UTC-midnight epoch seconds (#1084). An optional
  date that a provider sends blank or malformed reads as `None`; it used
  to pass through as text (#1063, #1064, #1066):

| Area | Fields |
|---|---|
| Options | `Options.expiration_dates` and `expiration_dates()` are `Vec<NaiveDate>`; `OptionContract.expiration`, `OptionChain.expiration_date`, `Options::loaded_expiration()`, `OptionContractUpdate.expiration` and `PriceUpdate.expiration` are `Option<NaiveDate>`; `Options::from_contracts` takes `Vec<NaiveDate>` |
| Economic and futures | `MacroObservation.date`, `TreasuryYield.date`, the treasury auction dates, `CotObservation.report_date`, `SeriesUpdate.date`; `EconomicSeriesMatch.observation_start` and `observation_end`, `FuturesQuote.expiration_date` |
| Filings | `EdgarFiling.filing_date` and `report_date`, `FactUnit.start`, `end` and `filed`, `FilingSearchHit.filed_date` and `period_ending`, `ProviderFiling.filing_date`, `RiskFactor.filing_date`, `FailToDeliver.date`, `CongressionalTrade.transaction_date` and `disclosure_date`, the `ExecutiveCompensation`, `EmployeeCount` and `InstitutionalHolding` dates, `EdgarFilingFile.filing_from` and `filing_to` (#1080) |
| Fundamentals and corporate | `AnalystEstimate.date`, `AnalystRecommendation.date`, `GradingAction.date`, `EarningsSurprise.date`, `CompanyProfile.ipo_date`, `EtfProfile.inception_date`, `ShortInterest.settlement_date`, `ShortVolume.date`, `ShareFloat.date`, `InsiderTrade.transaction_date`, `EarningsTrendPeriod.end_date`, `SecFiling.date`, `EarningsTranscript.date` |
| Indices and market | `IndexConstituent.date_first_added`, `IndexConstituentChange.date`, `SectorPerformanceHistory.date`, `SectorPe.date`, `IndustryPe.date` |
| Calendar | `MarketCalendarEntry.date`, `ReleaseDate.date` (#1080), `CalendarEvent.date`, `IpoCalendarEntry.ipo_date`, `EarningsCalendarEntry.report_date` and `fiscal_date_ending`, and the dates inside `CalendarDetail::Earnings` and `CalendarDetail::Dividend` |
| Discovery and search | `StockListing.list_date`, `TickerChange.date`, `SymbolMatch.ipo_date` and `delisted_date`, `SymbolDetails.list_date` |

```rust
// 3.4
let date: Option<&str> = surprise.date.as_deref();
let expiry: i64 = options.expiration_dates()[0];
let chain = ticker.options(Some(expiry)).await?;

// 4.0
let date: Option<NaiveDate> = surprise.date;
let expiry: NaiveDate = options.expiration_dates()[0];
let chain = ticker.options(Some(expiry)).await?;
```

  Period and quarter labels stay strings. Fields that held a date-time
  string are epoch seconds (#1080, #1102):

| 3.4 | 4.0 |
|---|---|
| `PressRelease.date: Option<String>` | `published_at: Option<i64>` |
| `News.time: String` | removed; read `published_at` |
| `MarketTime.open`, `close`, `time`, ISO 8601 strings | `Option<i64>` |
| `EdgarFiling.acceptance_date_time: String` | `Option<i64>` |
| `SectorData` and `IndustryData` `research_reports[i].report_date`, strings | `Option<i64>`; the item types are named `SectorResearchReport` and `IndustryResearchReport` |
| `ResearchReport.report_date`, epoch milliseconds | epoch seconds |
| `StockListing.delisted_utc`, `SymbolDetails.delisted_utc`, RFC 3339 strings | `delisted_at: Option<i64>` |
| `MarketSummaryQuote.regular_market_time: Option<FormattedValue<i64>>` | `Option<i64>` |

  `MarketCalendarEntry` gains `time: Option<i64>` for an entry with a time
  of day. `TreasuryAuctionQuery::from` and `to` take a `NaiveDate`, and
  `dates(from, to)` is removed; chain `.from(date).to(date)`. A market
  holiday's `open` and `close` from Yahoo's market status are local
  `HH:MM` at the market's UTC offset where they were ISO 8601 strings
  (#1080).
- `OptionChain.expiration_date` is `None`, JSON `null`, for contracts a
  provider did not date. It was `0`. An Alpha Vantage contract with an
  unparseable expiration carries `None` where it carried the epoch
  (#1063).
- `StockBar.timestamp_ms`, in milliseconds, is `timestamp`, in epoch
  seconds like every other bar. The JSON key `timestampMs` and the frame
  column follow (#1063).
- A required date that a provider sends malformed is now a
  response-structure error where it passed through as text: FRED and
  FiscalData series observations, World Bank series (a label such as
  `FY2023` included), Massive and Alpha Vantage economic series, CFTC
  `report_date` and FINRA `tradeReportDate`. Rows that were skipped for a
  missing date are still skipped (#1063).
- `MarketCalendar::fetch`, `earnings`, `ipos`, `dividends`, `splits` and
  `economic` take `NaiveDate` for `from` and `to`, and a `to` before
  `from` is `InvalidParameter`. A custom provider's
  `CalendarProvider::fetch_market_calendar` takes
  `range: Option<(NaiveDate, NaiveDate)>` in place of two strings; `None`
  is what `holidays()` and `market_status()` pass (#1064).

**Screeners**

- `finance::custom_screener` takes a typed `&ScreenerQuery` and returns
  `CustomScreenerResults`, a page of `ScreenerRow`s with `total`, `offset`
  and `records`, where it returned `ScreenerResults`. Numeric fields keep `gt`,
  `gte`, `lt`, `lte`, `eq` and `between`, and conditions combine with `and`,
  `or`, `ScreenerFilter::all` and `ScreenerFilter::any`. `Operator`,
  `LogicalOperator`, `ConditionValue`, `QueryCondition`, `QueryGroup`,
  `QueryOperand` and `ScreenerFieldExt` are removed, and `ScreenerField` is
  sealed (#1016, #1029, #1059).

```rust
// 3.4
let query = EquityScreenerQuery::new()
    .size(25)
    .sort_by(EquityField::IntradayMarketCap, false)
    .add_condition(EquityField::Region.eq_str("us"))
    .add_condition(EquityField::AvgDailyVol3M.gt(500_000.0));
let page = finance::custom_screener(query).await?;
let symbol = &page.quotes[0].symbol;

// 4.0
let query = EquityScreenerQuery::new()
    .count(25)?
    .sort_by(EquityField::MarketCap, SortOrder::Descending)
    .filter(EquityRegion.is(Region::UnitedStates))
    .filter(EquityField::AvgVolume3M.gt(500_000.0));
let page = finance::custom_screener(&query).await?;
let symbol = &page.rows[0].quote().symbol;
```

| 3.4 | 4.0 |
|---|---|
| `add_condition(c)`, `add_or_conditions(vec)` | `filter(c)`, `filter(ScreenerFilter::any(vec))` |
| `sort_by(field, ascending)` with a `bool` | `sort_by(field, SortOrder)` |
| `include_fields(vec)`, `add_include_field(field)` | `columns(fields)`; read a value with `row.get(field)` |
| `size(n)`, capped at 250 | `count(n)?`; above 250 (`MAX_COUNT`) is `InvalidParameter`. `ScreenerQuery` serializes the page size as `count` and still reads `size` |
| `top_operator(op)` | removed; nest `and` and `or` |
| Public fields `size`, `offset`, `sort_field`, `sort_type`, `include_fields`, `query` | `get_count()`, `get_offset()`, `get_sort_field()`, `get_sort_order()`, `get_columns()`, `get_filter()` |
| Public field `quote_type` | removed; the query type sets it. Build an `EquityScreenerQuery` or a `FundScreenerQuery`, and read the quote type as `F::QUOTE_TYPE`, a `ScreenerQuoteType` |
| `EquityField::Region`, `Sector`, `Industry`, `Exchange`, `PeerGroup` with `eq_str` | `EquityRegion`, `EquitySector`, `EquityIndustry`, `EquityExchange`, `EquityPeerGroup` with `is` and `any_of` over `Region`, `Sector`, `Industry`, `ExchangeCode` and `ScreenerPeerGroup` |
| `FundField::CategoryName`, `FundField::Exchange` | `FundCategory`, `FundExchange` |
| `EquityField::as_str()`, the Yahoo key | `name()`, the camelCase name every surface uses, such as `marketCap` |

- `EquityField` and `FundField` hold numeric fields only, under new names.
  `Ticker`, `CompanyShortName` and `PriceEarnings` are removed; the symbol
  and name are on `row.quote()`, and `PeRatio` stays. Fields not listed keep
  their name (#1016):

| 3.4 | 4.0 |
|---|---|
| `IntradayPrice`, `EodPrice`, `IntradayPriceChange`, `PercentChange` | `Price`, `ClosePrice`, `Change`, `ChangePercent` |
| `IntradayMarketCap`, `LastcloseMarketCap` | `MarketCap`, `MarketCapAtClose` |
| `Lastclose52WkHigh`, `Lastclose52WkLow`, `FiftyTwoWkPctChange` | `FiftyTwoWeekHigh`, `FiftyTwoWeekLow`, `FiftyTwoWeekChangePercent` |
| `DayVolume`, `EodVolume`, `AvgDailyVol3M` | `Volume`, `CloseVolume`, `AvgVolume3M` |
| `PctHeldInsider`, `PctHeldInst` | `InsiderOwnershipPercent`, `InstitutionalOwnershipPercent` |
| `ShortPctSharesOut`, `ShortPctFloat`, `ShortInterestPctChange` | `ShortPercentOfSharesOutstanding`, `ShortPercentOfFloat`, `ShortInterestChangePercent` |
| `BookValueShare`, `PriceBookRatio`, `PriceTangibleBook`, `MarketCapToRevenue` | `BookValuePerShare`, `PriceToBook`, `PriceToTangibleBook`, `PriceToSales` |
| `TevToRevenue`, `TevEbit`, `TevEbitda` | `EvToRevenue`, `EvToEbit`, `EvToEbitda` |
| `Roa`, `Roe`, `ReturnOnCapital` | `ReturnOnAssets`, `ReturnOnEquity`, `ReturnOnTotalCapital` |
| `ForwardDivPerShare`, `ForwardDivYield`, `ConsecutiveDivYears` | `ForwardDividendPerShare`, `ForwardDividendYield`, `ConsecutiveDividendGrowthYears` |
| `NetDebtEbitda`, `TotalDebtEbitda`, `TotalDebtEquity`, `LtDebtEquity` | `NetDebtToEbitda`, `TotalDebtToEbitda`, `TotalDebtToEquity`, `LongTermDebtToEquity` |
| `EbitInterestExp`, `EbitdaInterestExp`, `OcfToCurrentLiab` | `EbitToInterestExpense`, `EbitdaToInterestExpense`, `OperatingCashFlowToCurrentLiabilities` |
| `TotalRevenues`, `Revenue1YrGrowth`, `QuarterlyRevGrowth` | `TotalRevenue`, `RevenueGrowth1Y`, `QuarterlyRevenueGrowth` |
| `Ebitda1YrGrowth`, `NetIncome1YrGrowth`, `DilutedEps1YrGrowth` | `EbitdaGrowth1Y`, `NetIncomeGrowth1Y`, `EpsDilutedGrowth1Y` |
| `NetEpsBasic`, `NetEpsDiluted`, `BasicEpsContOps`, `DilutedEpsContOps` | `EpsBasic`, `EpsDiluted`, `EpsBasicContinuingOps`, `EpsDilutedContinuingOps` |
| `CommonSharesOut`, `TotalSharesOut`, `TotalCommonEquity` | `CommonSharesOutstanding`, `SharesOutstanding`, `CommonEquity` |
| `CashAndStInvestments`, `TotalCurrentLiab` | `CashAndShortTermInvestments`, `TotalCurrentLiabilities` |
| `LeveredFcf`, `UnleveredFcf`, `LeveredFcf1YrGrowth` | `LeveredFreeCashFlow`, `UnleveredFreeCashFlow`, `LeveredFreeCashFlowGrowth1Y` |
| `Capex`, `CashFromOps`, `CashFromOps1YrGrowth` | `CapitalExpenditure`, `CashFromOperations`, `CashFromOperationsGrowth1Y` |
| `FundField::InitialInvestment`, `FundField::AnnualReturnRank` | `MinInitialInvestment`, `AnnualReturnCategoryRank1Y` |

- Predefined screeners take options and report a typed screener (#1029):

| 3.4 | 4.0 |
|---|---|
| `finance::screener(Screener::DayGainers, 25)` | `finance::screener(Screener::DayGainers, &ScreenerOptions::new().count(25)?)` |
| `ScreenerResults.screener_type`, a `String` | `screener`, a `Screener`; JSON `type` reads `most-actives` where it read `MOST_ACTIVES` |
| `ScreenerResults.total`, an `Option<i64>` that was `None` for a predefined screener | `Option<u64>` holding Yahoo's count |
| `Screener::parse(s)`, `Screener::valid_types()` | `s.parse::<Screener>()`, `Screener::all()` |
| `Screener::as_scr_id()`, the Yahoo id such as `day_gainers` | `as_str()` or `to_string()`, the kebab-case name every surface uses, such as `day-gainers` |

- `ScreenerOptions` fields are private; read them with `get_count()` and
  `get_offset()`. `ScreenerOptions::count` returns a `Result`: a `count`
  above 250 is `InvalidParameter { param: "count", .. }` when the options
  are built, where 3.4 passed it on to Yahoo (#1038, #1059).
- `ScreenerQuote.short_name` and `exchange` are `Option<String>`. 3.4
  filled a missing name with the symbol and a missing exchange with `""`.
  `CustomScreenerResults.total` is `Option<u64>`: a total Yahoo does not
  send is `None` where it read `0`, and `next_offset` then keeps paging
  until a page comes back empty (#1059).
- A routed Yahoo screen returns `NotSupported` for criteria it cannot
  apply: a `country` that is not a region, `actively_trading`, `is_etf` and
  `is_fund`. 3.4 ignored them and returned rows the criteria should have
  excluded (#1038).
- `ScreenerQuoteType` no longer reads the `fund` and `funds` spellings; use
  `mutualfund` (#1029).
- The routed screen types `ScreenerFilters` and `ScreenerMatch` are
  `ScreenCriteria` and `ScreenMatch`, and `ScreenCriteria::sector` takes a
  `Sector` where it took a string (#1029).
- `discovery().screener(&criteria)` returns `ScreenResults` with `rows`,
  `total` and `offset`, where it returned a `Vec<ScreenMatch>`.
  `ScreenCriteria` fields are private, and the setters are unchanged. On
  Yahoo a `limit` above 250 is `InvalidParameter`, where it was clamped to
  250, and `ScreenMatch.exchange` is `None` where it was `Some("")`
  (#1059).
- Screener values were checked against the lists Yahoo publishes. The
  changes below still compile for a variant that survived, so a screen that
  matched nothing in 3.4 can start matching (#1014, #1024):
  - `Industry::screener_value()` joins a two-part name with the em dash
    Yahoo matches on, without spaces, where it wrote a spaced hyphen. This
    changes 31 values, `Industry::BanksDiversified` among them.
  - `Industry` drops `Coal`, `ForestProducts`, `ChemicalManufacturing`,
    `ManufacturingDiversified`, `MarinePortsAndServices`, `DataAnalytics`,
    `HardwareAndSoftwareDistribution`, `ClosedEndFundDebt`,
    `ClosedEndFundEquity`, `ClosedEndFundForeign` and `ExchangeTradedFund`,
    and their slugs no longer parse as an `Industry` or resolve on the
    industry routes. It gains `CokingCoal`, `RecreationalVehicles`,
    `PackagingAndContainers`, `FinancialConglomerates`,
    `EducationAndTrainingServices`, `AdvertisingAgencies`,
    `AirportsAndAirServices` and `Airlines`.
  - `ScreenerFundCategory` drops 32 variants: every `Eaa*` one,
    `UsAllocation15To30Equity` to `UsAllocation85PlusEquity`,
    `UsTargetDate2060`, `UsTargetDate2065Plus` and others Yahoo has no
    category for. It gains 35.
  - `ScreenerPeerGroup` keeps 17 of its 86 variants and gains 62, the fund
    peer groups that match equity rows among them.
  The field listing (`ScreenerFieldInfo::all`, `GET /v2/screeners/fields`)
  names every value that is accepted.

**Serialized JSON**

- Every public model serializes its field names in camelCase. Models that
  serialized their Rust names (`CompanyProfile`, `CryptoQuote`, the
  filings, economic, auction and provider models) change:
  `market_cap` is `marketCap`, `change_percent_24h` is `changePercent24h`.
  There is no snake_case fallback on read, so JSON you stored from these
  models, saved page cursors included, must be refetched or rewritten.
  Enum values and DataFrame column names do not change (#991, #993).
- EDGAR full-text search hits serialize `index`, `id`, `score` and `source`
  where they kept the wire's underscore keys.
  `TopHoldings.sector_weightings` deserializes from one flat object only
  (#993).
- REST and GraphQL responses already used camelCase and do not change.
- `Options` serializes a flat object where it serialized Yahoo's
  `optionChain.result[].options[]` envelope. The accessors (`calls()`,
  `puts()`, `expiration_dates()`, `strikes()`) are unchanged, and the same
  data is in the public fields `underlying_symbol`, `expiration_dates`,
  `strikes` and `chains`. `has_mini_options` is gone from `OptionChain` and
  from the JSON, as are the raw `quote` and `error` values. Stored `Options`
  JSON must be refetched. REST, GraphQL and MCP option responses keep their
  shape (#1028).

```json
{"underlyingSymbol": "AAPL", "expirationDates": ["2026-07-20"],
 "strikes": [215.0],
 "chains": [{"expirationDate": "2026-07-20", "calls": [], "puts": []}],
 "providerId": "yahoo"}
```

- Option contracts serialize `changePercent` where they wrote
  `percentChange` (#1031).
- Backtest enums change spelling. `SignalDirection` and `PositionSide`
  serialize in snake_case, `"long"` and `"scale_in"` where they wrote
  `"Long"` and `"ScaleIn"`, and `Display` prints the same lowercase text
  where it printed `LONG` and `SCALE_IN`. `OrderType` and `PositionSizing`
  carry a `type` tag, as in `{"type": "buy_limit", "limitPrice": 1.0}`,
  where the variant name was the key (#1030).
- Indicator summary JSON follows the renamed fields: `macd.line` for
  `macd.macd`, `aroon.up` and `aroon.down` for `aroonUp` and `aroonDown`,
  and `supertrend.isUptrend`, a boolean, for `supertrend.trend`.
  `StochasticData` writes `k` and `d` where it wrote `%K` and `%D` (#1030).

- `SecurityIdKind` serializes as the OpenFIGI `idType`, `"ID_CUSIP"`
  where it wrote `"Cusip"`, matching its `Display`. The 3.4 spellings
  still deserialize (#1081).

**Streaming**

- `subscribe()` and a stream builder's `build()` connect before returning,
  so an invalid URL, a TLS failure or a rejected key is an `Err` there
  instead of a stream that ends at once. The first connect retries up to
  three times within 30 seconds (#731).
- `NewsStream::subscribe`, `NewsStreamBuilder::build`,
  `EconomicStream::subscribe` and `EconomicStreamBuilder::build` return
  `Result` like the other streams; add `?`. An `EconomicStream` with no
  FRED key configured is `ProviderNotConfigured` there. A Massive-backed
  `subscribe()` or `build()` returns `AuthenticationFailed` for a rejected
  key where it returned `Stream { kind: Connect }` (#1040, #1041).
- Every stream yields `finance_query::Result<T>` where it yielded `T`:
  `PriceStream`, `TradeStream`, `DepthStream`, `OptionsChainStream`,
  `NewsStream`, `EconomicStream` and `AlertStream`, and a batched stream
  yields `Result<Vec<T>>`. A stream that fails for good yields one `Err`
  and then ends; one closed with `close()` or by dropping every handle ends
  with no error (#1040):

```rust
// 3.4
while let Some(price) = stream.next().await {
    println!("{} {}", price.symbol, price.price);
}

// 4.0
while let Some(price) = stream.next().await {
    let price = price?;
    println!("{} {}", price.symbol, price.price);
}
```

  The terminal errors are `Stream { kind: Connect }` once
  `max_reconnect_attempts` reconnects have failed, `AuthenticationFailed`
  when a Massive reconnect is rejected, and `AuthenticationFailed`,
  `NotEntitled` or `ProviderNotConfigured` from an `EconomicStream` poll. A
  dropped connection or a server close frame that reconnects, an
  undecodable frame, a news source that fails to load and any other failed
  poll are logged and not yielded (#1040, #1049).
  One error does not end the stream: a consumer that falls more than the
  channel capacity behind gets `Stream { kind: Lagged }` in place of the
  updates it missed, where 3.x skipped them silently. A loop that returns
  on every `Err` stops there, so match `StreamErrorKind::Lagged` and
  continue when a gap is acceptable (#1052).
  `AlertExt` and `StreamBatchExt` take streams of `Result` items.
- `OptionsChainStream::add` and `remove` are `add_underlyings` and
  `remove_underlyings`. `Tickers::remove_symbols` is no longer `async`;
  drop the `.await` (#1041).

- `PriceUpdate` field renames, with the JSON keys on REST and WebSocket
  following the struct (#924, #1079):

| 3.4 | 4.0 |
|---|---|
| `id` | `symbol` |
| `time` | `timestamp_ms` (`Option<i64>`; JSON `timestampMs`) |
| `expire_date` | `expiration` (`Option<NaiveDate>`) |
| `options_type` (field and frame column) | `option_type` |
| `strike_price`, JSON `strikePrice` | `strike` |
| `vol_24hr`, JSON `vol24hr` | `volume_24h`, JSON `volume24h` |
| `vol_all_currencies`, JSON `volAllCurrencies` | `volume_all_currencies`, JSON `volumeAllCurrencies` |

- `PriceUpdate::timestamp_ms`, `expiration`, `strike` and
  `underlying_symbol` are `Option`. They were `0` or `""` when absent; the
  last three are now left out of the JSON. Volume, size and open interest
  fields are `f64` (were `i64`), `mini_option` is `bool` and serializes as
  `true` or `false`, and `price_hint` is `u8` (#924).
- `PriceUpdate::currency`, `exchange`, `short_name`, `from_currency` and
  `last_market` are `Option<String>`, and `open_interest` is `Option<f64>`.
  They were `""` or `0.0` when the feed left them out; the JSON keys are now
  omitted and the GraphQL fields are nullable. A zero open interest is kept
  as `Some(0.0)` on an option tick and is `None` on any other quote type
  (#951).
- Every other `PriceUpdate` field a feed can leave out is `Option` as
  well: `market_hours`, `change`, `change_percent`, `day_volume`,
  `day_high`, `day_low`, `open_price`, `previous_close`, `last_size`,
  `bid`, `bid_size`, `ask`, `ask_size`, `price_hint`, `volume_24h`,
  `volume_all_currencies`, `circulating_supply`, `market_cap`,
  `option_type` and `mini_option`. They were `0.0`, `false` or `Call` when
  absent, and the JSON key is now omitted. `OptionType` and
  `MarketHoursType` no longer implement `Default` (#1079).
- `PriceUpdate.price` is `Option<f64>` too, `None` on a tick with no
  price where it was `0.0`. The JSON key is omitted, the GraphQL field is
  `Float`, and the frame column is null (#1099):

```rust
// 3.4
println!("{}: {:.2}", update.symbol, update.price);

// 4.0
if let Some(price) = update.price {
    println!("{}: {price:.2}", update.symbol);
}
```

- `TradeTick.size` is `Option<f64>` and `TradeTick::notional()` returns
  `Option<f64>`, `None` (JSON `null`) for a print without a size where
  both were `0.0` (#1108).
- `TradeStreamBuilder::build` with `AssetClass::Forex` or
  `AssetClass::Indices` is `InvalidParameter` for `asset_class`, where it
  was `Stream { kind: Connect }` (#1110).
- GraphQL `GqlPriceUpdate.timestampMs` is the new `EpochMillis` scalar, a
  JSON number of milliseconds since the Unix epoch, where it was `Int`. A
  generated client needs a 64-bit mapping for the scalar (#951).
- `OptionContractUpdate` renames `contract_symbol`, `underlying` and `time`
  to `symbol`, `underlying_symbol` and `timestamp_ms`, and its `volume` and
  `open_interest` are `Option<f64>`. `TradeTick` and `OrderBookUpdate`
  rename `time` to `timestamp_ms: Option<i64>`. The frame column is still
  `timestamp` (#924).
- `AlertCondition::VolumeAbove` holds an `f64`: write
  `VolumeAbove(1_000.0)`. `CotObservation` open interest and position
  fields are `Option<f64>` (#924).
- `AlertEvent` drops `symbol`, `price`, `change_percent` and `time`; read
  them from `event.update`, the triggering `PriceUpdate` (#740).
- `PriceSource::Polygon(AssetClass)` is `PriceSource::Massive(AssetClass)`,
  behind the `massive` feature (#989).

**Errors**

- `FinanceError` variants drop the `Error` suffix and carry typed fields
  (#926):

| 3.4 | 4.0 |
|---|---|
| `HttpError(e)`, `JsonParseError(e)` | `Http { source, .. }`, `Json { source, .. }`, with boxed sources and a `provider` field (#1110) |
| `RuntimeError(e)` | `Io(e)` |
| `NetworkError { api }` | `Network { provider }` |
| `ExternalApiError { api, status }` | `ExternalApi { provider, service, status }` |
| `MacroDataError { provider, context }` | `Provider { provider, context }` |
| `Timeout { timeout_ms }` | `Timeout { timeout }`, a `Duration` |
| `RateLimited { retry_after: Some(secs) }` | `retry_after` is an `Option<Duration>` |
| `ResponseStructureError`, `FeedParseError`, `IndicatorError`, `TranslationError`, `InternalError`, `ServerError` | `ResponseStructure`, `FeedParse`, `Indicator`, `Translation`, `Internal`, `Server` |
| `ApiError(msg)`, `UnexpectedResponse(msg)` | `Provider { provider, context }` |
| `NoProviderAvailable { operation, .. }` | `NoProviderAvailable { capability, .. }` |
| `StreamError::ConnectionFailed(msg)` and the other `StreamError` variants | `FinanceError::Stream { kind, context }` with `StreamErrorKind::{Connect, Protocol, Closed}` |

- Provider fields are the `Provider` enum where they were `String`
  (`Option<Provider>` on `ExternalApi`), and error messages print the
  provider id: `fred`, not `FRED`. To test an HTTP error for a timeout,
  downcast the source:
  `source.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_timeout())`.
- `Ticker::client_handle` and `Tickers::client_handle` return
  `Result<ClientHandle>`; add `?` (#926).
- `errors` on batch responses is `SymbolMap<SymbolError>`, where the values
  were strings. Read `error.category` and `error.message`; in JSON each
  entry is `{"category": "not_found", "message": "..."}` (#984).
- `ErrorCategory` gains `Provider`, which `FinanceError::Provider` reports
  where it reported `Parsing` or `Other`. Yahoo auth failures are
  `Provider` errors where they were `Internal`, and an invalid proxy URL is
  `InvalidParameter` (#984).
- `AuthenticationFailed`, `NotEntitled`, `RateLimited`, `Timeout` and
  `Server` gain a `provider: Option<Provider>` field, which routed calls
  fill in, and `SymbolNotFound` and `ResponseStructure` gain the same
  field. `FinanceError::provider()` reads it from any variant. `ErrorCategory`
  gains `Network`, which `Http`, `Network`, `Stream` and `Io` report where
  they reported `Other` (#1031).
- `ErrorCategory` is `#[non_exhaustive]`; a `match` on it needs a `_` arm
  (#926).
- A custom screener query that Yahoo rejects is
  `InvalidParameter { param: "query", .. }`, which the server answers with
  400. An empty `all`, `any` or `any_of`, a non-finite operand and a
  `between` whose bounds are reversed are `InvalidParameter` when the query
  runs (#1029).
- Every `FinanceError` variant with named fields is `#[non_exhaustive]`.
  Add `..` to a pattern, and build an error through its constructor, which
  is the variant name in snake_case: `invalid_parameter(param, reason)`,
  `timeout(duration)`, `stream(kind, context)`. Two differ:
  `FinanceError::Provider` is built with `provider_error(provider, context)`
  because `provider()` is the accessor, and a `SymbolNotFound` with no
  symbol is `not_found(context)`. A `provider: Some(p)` field becomes
  `.with_provider(p)`, and `service: Some(s)` on `ExternalApi` becomes
  `.with_service(s)` (#1039):

```rust
// 3.4
let err = FinanceError::AuthenticationFailed { context: "missing API key".to_string() };
if let FinanceError::SymbolNotFound { symbol, context } = &err {}

// 4.0
let err = FinanceError::authentication_failed("missing API key");
if let FinanceError::SymbolNotFound { symbol, context, .. } = &err {}
```

- `FinanceError::retry_after_secs()`, an `Option<u64>`, is `retry_after()`,
  an `Option<Duration>` (#1041).
- `FinanceError::Http` and `FinanceError::Json` are struct variants with
  `provider: Option<Provider>` and `source`. Match `Http { source, .. }`,
  and build one with `FinanceError::http(source)` or
  `FinanceError::json(source)`, then `.with_provider(p)`. Errors from the
  provider functions at the crate root and in the provider modules
  (`edgar`, `fred`, `coingecko`, `fmp`, `alphavantage` and the others)
  report that provider from `provider()`, where they reported `None`
  (#1110):

```rust
// 3.4
if let FinanceError::Http(source) = &error { eprintln!("transport: {source}") }

// 4.0
if let FinanceError::Http { source, .. } = &error { eprintln!("transport: {source}") }
```

- Error categories moved for these cases, in `category()` and in a batch
  response's `SymbolError.category` (#1110):

| Error | 3.4 | 4.0 |
|---|---|---|
| `ProviderNotConfigured`, `ProviderNotRegistered`, `Indicator` | `Other` | `Validation` |
| `Http` that timed out | `Network`, no `retry_after()` | `Timeout`, `retry_after()` of 2 seconds |
| `Http` whose body is not valid JSON | `Network`, retriable | `Parsing`, not retriable |

- In a set that holds Yahoo and has no `CALENDAR` route, the calendar
  falls back to the local NYSE and NASDAQ calendar after Yahoo. A calendar
  kind neither serves (earnings, IPOs, dividends, splits, economic)
  returns `NoProviderSupports` naming both, where it returned
  `NotSupported` from Yahoo, and `Providers::health()` lists
  `LocalMarketCalendar` (#1115).
- `BacktestError` variants drop the `Error` suffix (#1030):

| 3.4 | 4.0 |
|---|---|
| `StrategyError(msg)`, `PositionError(msg)`, `IndicatorError(e)` | `Strategy(msg)`, `Position(msg)`, `Indicator(e)` |
| `ChartError(msg)`, a `String` | `Chart(source)`, the upstream error boxed as its `source()` |

**Percent points and fractions**

- Stop multiplying by 100 on these Yahoo fields, which are now percent
  points: `EarningsSurprise.surprise_percent` from Yahoo (#747); and, in
  `quoteSummary`, earnings history `surprise_percent`, institution and fund
  `held_percent` and `change_percent`, major holders, key statistics
  `held_percent_*`, `short_percent_of_float` and `shares_percent_shares_out`,
  net share purchase activity, top holdings, fund and equity performance
  returns, and the screener moving-average change percents. ETF holding
  `weight` stays a fraction. REST, GraphQL and MCP change the same way
  (#904).
- Backtest outputs are fractions (`0.05` is 5%). Fields whose value changed
  are renamed so old code fails to compile; multiply by 100 where you
  printed percents (#741):

| 3.4 | 4.0 |
|---|---|
| `total_return_pct`, `annualized_return_pct` | `total_return`, `annualized_return` |
| `avg_trade_return_pct`, `avg_win_pct`, `avg_loss_pct` | `avg_trade_return`, `avg_win_return`, `avg_loss_return` |
| `Trade.return_pct` | `net_return` |
| `benchmark_return_pct`, `buy_and_hold_return_pct` | `benchmark_return`, `buy_and_hold_return` |
| `BenchmarkMetrics.alpha` | `jensens_alpha` |
| `MonteCarloResult.total_return` | `total_return_dist` |
| `Position::unrealized_return_pct()` | `unrealized_return()` |
| `max_drawdown_pct`, `EquityPoint.drawdown_pct`, `time_in_market_pct` | `max_drawdown`, `drawdown`, `time_in_market` (same value) |
| `max_drawdown_percentage()` | removed; use `max_drawdown * 100.0` |
| REST and GraphQL `totalReturnPct`, `annualizedReturnPct`, `avgTradeReturnPct`, `avgWinPct`, `avgLossPct`, `returnPct`, `maxDrawdownPct`, `drawdownPct`, `timeInMarketPct` | `totalReturn`, `annualizedReturn`, `avgTradeReturn`, `avgWinReturn`, `avgLossReturn`, `netReturn`, `maxDrawdown`, `drawdown`, `timeInMarket` |

- Backtest inputs that held fractions under a `_pct` name are renamed `_rate`
  or `_fraction`, with no aliases in the library, REST, GraphQL or MCP
  (#914):

| 3.4 | 4.0 |
|---|---|
| `commission_pct`, `slippage_pct`, `spread_pct`, `transaction_tax_pct` | `commission_rate`, `slippage_rate`, `spread_rate`, `transaction_tax_rate` |
| `maintenance_margin_pct` | `maintenance_margin_rate` |
| `stop_loss_pct`, `take_profit_pct`, `trailing_stop_pct` | `stop_loss_rate`, `take_profit_rate`, `trailing_stop_rate` |
| `bracket_stop_loss_pct`, `bracket_take_profit_pct`, `bracket_trailing_stop_pct` | `bracket_stop_loss_rate`, `bracket_take_profit_rate`, `bracket_trailing_stop_rate` |
| `trail_pct` (`TrailingStop`, `TrailingTakeProfit`) | `trail_rate` |
| `position_size_pct` | `position_size_fraction` |
| `PositionSizing::Atr` `risk_pct` | `risk_fraction` |
| `PositionSizing::VolatilityTarget` `target_vol_pct` | `target_vol` |

- The `StopLoss` and `TakeProfit` conditions name their field
  `stop_loss_rate` and `take_profit_rate`, where both were `pct`. The value
  is still a fraction (#949).
- `five_year_avg_dividend_yield` on `SummaryDetail` and `Quote` is a
  fraction like `dividend_yield`: `0.46` becomes `0.0046`, and its `fmt`
  string reads `0.46%`. Yahoo sends this one field in percent points. REST,
  GraphQL, MCP and frames carry the new value (#949).
- `dividend_yield` on a predefined screener's `ScreenerQuote` is a fraction
  like `Quote.dividend_yield`: `0.78` becomes `0.0078`. REST, GraphQL, MCP
  and frames carry the new value. Custom screener filters and columns stay
  in percent points, so `EquityField::ForwardDividendYield.gt(3.0)` means
  a yield above 3% (#1029).
- The strategy refs `price_change_pct()` and `gap_pct()` are
  `price_change_rate()` and `gap_rate()` and return fractions: write
  `price_change_rate().above(0.02)` where it was
  `price_change_pct().above(2.0)` (#1030).
- ZigZag takes its reversal threshold as a fraction under the same names:
  `zigzag(&highs, &lows, 0.05)` and `Indicator::zigzag(0.05)` where the
  argument was `5.0`. A `5.0` still compiles and now means 500% (#1030).

**Backtesting and indicators**

- `Indicator` variants are `#[non_exhaustive]` struct variants built through
  constructors, and the enum is no longer `Copy`: clone it where it was
  copied. `Indicator::with_defaults` and the `IndicatorType` alias are
  removed (#1030):

| 3.4 | 4.0 |
|---|---|
| `Indicator::Sma(20)`, `Indicator::Rsi(14)`, `Indicator::Obv` | `Indicator::sma(20)`, `Indicator::rsi(14)`, `Indicator::obv()` |
| `Indicator::PivotPointsStandard`, `Indicator::PivotPointsFibonacci` | `Indicator::pivot_points()`, `Indicator::fibonacci_pivot_points()`, the variants `PivotPoints` and `FibonacciPivotPoints` (#1077) |
| `Indicator::Macd { fast: 12, slow: 26, signal: 9 }` | `Indicator::macd(12, 26, 9)` |
| `Indicator::Bollinger { period, std_dev }` | `Indicator::bollinger_bands(period, std_dev)`, the variant `BollingerBands` |
| `Indicator::Ichimoku { conversion, base, lagging, displacement }` | `Indicator::ichimoku(conversion, base, span_b, lagging, displacement)` |

- Indicator results and their fields use one name each (#1030):

| 3.4 | 4.0 |
|---|---|
| `BollingerBands` | `BollingerBandsResult` |
| `SuperTrendResult`, `SuperTrendData`, `SuperTrendFollow` | `SupertrendResult`, `SupertrendData`, `SupertrendFollow` |
| `IndicatorResult::Bollinger`, `Keltner`, `Donchian`, `SuperTrend` | `IndicatorResult::BollingerBands`, `KeltnerChannels`, `DonchianChannels`, `Supertrend` |
| `MacdResult.macd_line`, `signal_line` | `line`, `signal` |
| `AroonResult.aroon_up`, `aroon_down` | `up`, `down` |
| `MacdData.macd` | `line` |
| `AroonData.aroon_up`, `aroon_down` | `up`, `down` |
| `SuperTrendData.trend`, `"up"` or `"down"` | `SupertrendData.is_uptrend`, a `bool` |

- `indicators::sma` and `ema`, and `Chart::sma` and `Chart::ema`, return a
  `Result` and reject a zero period; add `?` (#1030).
- Ichimoku takes the Span B period as `span_b`, after `base`:
  `ichimoku(&highs, &lows, &closes, 9, 26, 52, 26, 26)`. 3.4 used twice
  the `base` period for Span B. `Indicator::warmup_bars` for the default Ichimoku is 78 where it
  was 52, so a `StrategyBuilder` strategy that reads Ichimoku warms up for
  26 more bars (#1030).
- Strategy refs are renamed like their indicators, and one comparison
  method takes either a ref or an `f64` (#1030, #1076):

| 3.4 | 4.0 |
|---|---|
| `above_ref(r)`, `below_ref(r)`, `crosses_above_ref(r)`, `crosses_below_ref(r)` | `above(r)`, `below(r)`, `crosses_above(r)`, `crosses_below(r)` |
| `bollinger(..)`, `donchian(..)`, `mcginley(..)` | `bollinger_bands(..)`, `donchian_channels(..)`, `mcginley_dynamic(..)` |
| `keltner(period, multiplier, atr_period)` | `keltner_channels(period, atr_period, multiplier)` |
| `coppock_curve(wma_period, long_roc, short_roc)` | `coppock_curve(long_roc, short_roc, wma_period)` |
| `ichimoku()`, `ichimoku_custom(conversion, base, lagging, displacement)` | `ichimoku(conversion, base, span_b, lagging, displacement)`; the 3.4 default is `ichimoku(9, 26, 52, 26, 26)` |
| `macd(..).signal_line()` | `macd(..).signal()` |
| `StochasticRsiRef` | `StochasticRsiKRef` |
| `supertrend(..).uptrend()` | `supertrend(..).is_uptrend()` |
| `SupertrendUptrendRef` | `SupertrendIsUptrendRef` |
| `BollingerConfig`, `DonchianConfig`, `KeltnerConfig` | `BollingerBandsConfig`, `DonchianChannelsConfig`, `KeltnerChannelsConfig` |
| `PriceChangePct`, `GapPct` | `PriceChangeRate`, `GapRate` |
| `BullPowerRef`, `BearPowerRef` | `ElderBullPowerRef`, `ElderBearPowerRef`, from `elder_ray(p).bull_power()` and `bear_power()` |

  `coppock_curve` keeps its name and its three arguments are all `usize`,
  so a call in the 3.4 order compiles and computes a different curve. The
  conditions `AboveRef`, `BelowRef`, `CrossesAboveRef` and `CrossesBelowRef`
  are removed, and `Above`, `Below`, `CrossesAbove` and `CrossesBelow` take
  two type parameters. Ref structs and their config types no longer expose
  fields, and `AlmaConfig` and `ParabolicSarConfig` are removed.
  `AccumulationDistributionRef`, `ChaikinOscillatorRef`, `ObvRef`,
  `TrueRangeRef` and `VwapRef` are no longer `Copy`; clone one to reuse it.
- `required_indicators` on `Strategy`, `Condition` and `IndicatorRef`
  returns `Vec<Indicator>` where it returned `Vec<(String, Indicator)>`.
  The engine stores each series under `Indicator::keys()`, so a strategy
  that named its own series reads the fixed key, as in
  `ctx.indicator("sma_20")`; a key no required indicator produces reads
  `None`. Four key families changed: `supertrend_uptrend_10_3` is
  `supertrend_is_uptrend_10_3`, Keltner keys end
  `{period}_{atr_period}_{multiplier}` where the multiplier came second,
  Coppock keys end `{long_roc}_{short_roc}_{wma_period}` where
  `wma_period` came first, and Ichimoku keys carry `span_b` after `base`,
  as in `ichimoku_base_line_9_26_52_26_26` (#1030).
- Every built-in series key now starts with its indicator function name,
  and a multi-output key is `{function}_{output}_{params}`. Keys that
  already matched (`sma_`, `ema_`, `rsi_`, `macd_`, `supertrend_`, `aroon_`,
  `stochastic_` and others) are unchanged. `{p}` is the parameter list,
  in the order given above. Fibonacci retracement keys gain the period;
  3.4 had none (#1060):

| 3.4 | 4.0 |
|---|---|
| `mcginley_{p}` | `mcginley_dynamic_{p}` |
| `stoch_rsi_k_{p}`, `stoch_rsi_d_{p}` | `stochastic_rsi_k_{p}`, `stochastic_rsi_d_{p}` |
| `ao_{p}` | `awesome_oscillator_{p}` |
| `coppock_{p}` | `coppock_curve_{p}` |
| `psar_{p}` | `parabolic_sar_{p}` |
| `chop_{p}` | `choppiness_index_{p}` |
| `chaikin_osc` | `chaikin_oscillator` |
| `ad` | `accumulation_distribution` |
| `bop`, `bop_{p}` | `balance_of_power`, `balance_of_power_{p}` |
| `bollinger_{upper,middle,lower}_{p}` | `bollinger_bands_{upper,middle,lower}_{p}` |
| `keltner_{upper,middle,lower}_{p}` | `keltner_channels_{upper,middle,lower}_{p}` |
| `donchian_{upper,middle,lower}_{p}` | `donchian_channels_{upper,middle,lower}_{p}` |
| `elder_bull_{p}`, `elder_bear_{p}` | `elder_ray_bull_power_{p}`, `elder_ray_bear_power_{p}` |
| `ichimoku_conversion_{p}` | `ichimoku_conversion_line_{p}` |
| `ichimoku_base_{p}` | `ichimoku_base_line_{p}` |
| `ichimoku_leading_a_{p}` | `ichimoku_leading_span_a_{p}` |
| `ichimoku_leading_b_{p}` | `ichimoku_leading_span_b_{p}` |
| `ichimoku_lagging_{p}` | `ichimoku_lagging_span_{p}` |
| `pivot`, `pivot_{r1,r2,r3,s1,s2,s3}` | `pivot_points_{pivot,r1,r2,r3,s1,s2,s3}` |
| `fib_pivot`, `fib_pivot_{r1,r2,r3,s1,s2,s3}` | `fibonacci_pivot_points_{pivot,r1,r2,r3,s1,s2,s3}` |
| `ha_{open,high,low,close}` | `heikin_ashi_{open,high,low,close}` |
| `fib_{swing_high,swing_low}` | `fibonacci_retracement_{swing_high,swing_low}_{p}` |
| `fib_{23_6,38_2,50,61_8,78_6}` | `fibonacci_retracement_level_{23_6,38_2,50,61_8,78_6}_{p}` |

  The indicator summary frame columns `elder_ray_bull_power` and
  `elder_ray_bear_power` are a separate namespace from these keys.
- `Strategy::setup` takes `IndicatorSeries<'_>`, read with `get(key)`,
  where it took the `HashMap`. `StrategyContext::indicators` and
  `indicator_index` are private; use `ctx.indicator(key)` and
  `ctx.indicator_prev(key)` (#1030).
- `PositionExtremes` and `HtfIndicatorSpec` are `#[non_exhaustive]`.
  `PendingOrder`, `SizingContext`, `PerformanceMetrics::calculate` and the
  cost and sizing helpers on `BacktestConfig`, such as
  `calculate_commission`, `calculate_position_size` and
  `apply_entry_slippage`, are no longer public (#1030, #1042).
- A backtest run without a config annualizes on the chart interval:
  `Ticker::backtest(.., None)`, `Ticker::backtest_with_benchmark` and
  `Tickers::backtest` set `bars_per_year` from `interval.bars_per_year()`,
  1638 for `OneHour` and 52 for `OneWeek`, where they used 252 for every
  interval. Sharpe, Sortino and the annualized figures of an intraday or
  weekly run change; a daily run is unaffected (#1042).
- `atr`, `patterns`, `MacdResult` and `BollingerBandsResult` are under
  `finance_query::indicators` where they were also at the crate root.
  `IndicatorSeries::get` returns `Option<&[Option<f64>]>` where it returned
  a `&Vec` (#1042).
- `IndicatorError::InvalidPeriod` is removed. A bad period, a bad
  `deviation_rate` and an unsupported indicator are all
  `InvalidParameter { param, reason }`, and inputs of different lengths are
  `LengthMismatch`. The enum gains `Custom`, which boxes an error from a
  custom indicator (#1042, #1077).
- The struct variants of `PositionSizing`, `OrderType` and
  `MonteCarloMethod` are `#[non_exhaustive]`; a pattern needs `..`, and a
  literal becomes a constructor (#1042):

| 3.4 | 4.0 |
|---|---|
| `PositionSizing::Atr { risk_fraction, atr_period, atr_multiple }` | `PositionSizing::atr(risk_fraction, atr_period, atr_multiple)` |
| `PositionSizing::VolatilityTarget { .. }`, `FractionalKelly { .. }` | `PositionSizing::volatility_target(target_vol, lookback)`, `fractional_kelly(kelly_fraction, lookback_trades)` |
| `OrderType::BuyLimit { .. }`, `BuyStop`, `SellLimit`, `SellStop`, `BuyStopLimit` | `OrderType::buy_limit(limit_price)`, `buy_stop(stop_price)`, `sell_limit(limit_price)`, `sell_stop(stop_price)`, `buy_stop_limit(stop_price, limit_price)` |
| `MonteCarloMethod::BlockBootstrap { .. }`, `StationaryBootstrap { .. }` | `MonteCarloMethod::block_bootstrap(block_size)`, `stationary_bootstrap(mean_block_size)` |

- A `SignalStrength` outside `0.0..=1.0` fails to deserialize (#1042).
- Bull/Bear Power and Elder Ray were the same calculation under two names.
  One indicator remains, Elder Ray (#1042):

| 3.4 | 4.0 |
|---|---|
| `indicators::bull_bear_power(h, l, c, p)`, `BullBearPowerResult` | `indicators::elder_ray(h, l, c, p)`, `ElderRayResult` with the same `bull_power` and `bear_power` fields |
| `Indicator::BullBearPower(p)`, `IndicatorResult::BullBearPower` | `Indicator::elder_ray(p)`, `IndicatorResult::ElderRay` |
| Series keys `bull_power_{p}`, `bear_power_{p}` | `elder_ray_bull_power_{p}`, `elder_ray_bear_power_{p}` |
| `IndicatorsSummary.bull_bear_power`, `BullBearPowerData`; JSON `bullBearPower` | `elder_ray`, `ElderRayData`; JSON `elderRay` |
| `IndicatorsSummary.elder_ray_index`, JSON `elderRayIndex`, which held the same values | `elder_ray`, JSON `elderRay` (#1077) |
| `refs::bull_power(p)`, `refs::bear_power(p)`, `refs::elder_bull_power(p)`, `refs::elder_bear_power(p)` | `refs::elder_ray(p).bull_power()`, `refs::elder_ray(p).bear_power()` |
| Strategy spec names `bullPower`, `bearPower`, `elderBullPower`, `elderBearPower` | `{"elderRay": {"period": 13, "output": "bullPower"}}`, or `"bearPower"` |

- A ratio with no finite value is `None` where it was `f64::MAX`:
  `PerformanceMetrics.profit_factor`, `calmar_ratio`, `omega_ratio` and
  `tail_ratio` are `Option<f64>`, `null` in JSON and frames, so a run with
  no losing trade has no profit factor. The same fields on `ComparisonRow`,
  with `rank_score`, are `Option<f64>`, `ParetoPoint.scores` is
  `Vec<Option<f64>>`, and `MonteCarloResult.profit_factor` is
  `PercentileStats<Option<f64>>` (#1042).
- The same holds for `sharpe_ratio`, `sortino_ratio`, `kelly_criterion`,
  `recovery_factor` and `martin_ratio` on `PerformanceMetrics`, and for
  `sharpe_ratio`, `sortino_ratio` and `kelly_criterion` on `ComparisonRow`.
  `BacktestResult::rolling_sharpe` is `Vec<Option<f64>>`,
  `MonteCarloResult.sharpe_ratio` is `PercentileStats<Option<f64>>`, and
  `BenchmarkMetrics.information_ratio` is `None` where it was `0.0` for a
  zero tracking error. In the risk module, `risk::omega_ratio`,
  `risk::kelly_criterion`, `RiskSummary.omega_ratio` and
  `RiskSummary.kelly_criterion` are `Option<f64>`. `None` means unbounded upward, such as a positive return
  with no volatility, so rankings and the optimizer place it first
  (#1048).
- `RiskSummary` names its ratios like `PerformanceMetrics`: `sharpe`,
  `sortino`, `calmar`, `kelly` and `omega` are `sharpe_ratio`,
  `sortino_ratio`, `calmar_ratio`, `kelly_criterion` and `omega_ratio`, in
  Rust, JSON (`sharpeRatio`), frames, GraphQL, REST and MCP, with no
  aliases. `var_95`, `var_99`, `parametric_var_95`, `cvar_95`, `cvar_99`
  and `parametric_cvar_95` are `Option<f64>`, `None` (`null`) where they
  were `0.0` for too little data. The `risk` feature no longer enables
  `indicators`; add it if you relied on that (#1083).
- `BenchmarkMetrics.tracking_error` is `Option<f64>`, and `None` (`null`
  in JSON) where it was `0.0` because fewer than 2 bars aligned with the
  benchmark (#1051). `beta` and `jensens_alpha` are `Option<f64>` too:
  `beta` is `None` in the same case and for a benchmark with no variance,
  and `jensens_alpha` is `None` whenever `beta` is (#1054).
- `PerformanceMetrics.sqn` and `ComparisonRow.sqn` are `Option<f64>`, and
  `tail_ratio` is `None` where it was `Some(0.0)` for fewer than 2 trades.
  For these two fields `None` covers two cases: unbounded upward (a zero
  5th-percentile return with a positive 95th, or zero deviation) and
  undefined (fewer than 2 trades). `ComparisonReport::winner()` returns
  `Option<&str>` (#1060).
- Every metric with no defined value is `None`, where several were `0.0`
  (#1101):
  - `sharpe_ratio`, `sortino_ratio`, `calmar_ratio`, `profit_factor`,
    `kelly_criterion`, `omega_ratio`, `tail_ratio`, `recovery_factor` and
    `martin_ratio` are `None` for no trades, a flat curve, fewer than 2
    returns, or a zero denominator over a zero numerator. A ranking puts
    an undefined `None` last and an unbounded one first.
  - `annualized_return` on `PerformanceMetrics` and `ComparisonRow` is
    `Option<f64>`: `None` for a curve spanning no time, an overflowing
    rate and a period slice under half a year. It is computed from the
    first and last timestamps, so it changes wherever `bars_per_year` did
    not match the series' calendar span, and `calmar_ratio` and
    `martin_ratio` follow it.
  - `win_rate`, `avg_trade_return`, `avg_trade_duration_secs` and
    `expectancy` are `Option<f64>`, `None` without trades.
    `avg_win_return`, `avg_win_duration_secs` and `largest_win` are `None`
    without a winning trade, and the loss fields without a losing trade.
    `ComparisonRow.win_rate` and `expectancy` follow.

```rust
// 3.4
let pct = result.metrics.annualized_return * 100.0;
let win = result.metrics.win_rate * 100.0;

// 4.0
let pct = result.metrics.annualized_return.map(|r| r * 100.0);
let win = result.metrics.win_rate.map(|r| r * 100.0);
```

- Backtest metrics use their textbook definitions, and two renames mark
  the ones whose meaning moved (#1109):

| 3.4 | 4.0 |
|---|---|
| `PerformanceMetrics.serenity_ratio`, JSON `serenityRatio` | `martin_ratio`, `martinRatio`: excess annualized return over the ulcer index |
| `PerformanceMetrics.ulcer_index`, `RiskSummary.ulcer_index`, JSON `ulcerIndex` | `ulcer_index_percent`, `ulcerIndexPercent`, 0 to 100 as before |
| `BacktestEngine::run_with_benchmark(.., benchmark_symbol, benchmark_candles)` | the same with `benchmark_dividends: &[Dividend]` after `benchmark_candles`; pass `&[]` for a price-only benchmark |

```rust
// 3.4
let ulcer = result.metrics.ulcer_index;
engine.run_with_benchmark("AAPL", &candles, strategy, &dividends, "SPY", &spy)?;

// 4.0
let ulcer = result.metrics.ulcer_index_percent;
engine.run_with_benchmark("AAPL", &candles, strategy, &dividends, "SPY", &spy, &spy_dividends)?;
```

  `PerformanceMetrics` gains `annualized_volatility` and `payoff_ratio`,
  `BacktestConfig` gains `benchmark_bars_per_year`, which the paired
  benchmark metrics use when set, and a portfolio `SymbolData` gains
  `bars_per_year` and `with_bars_per_year` for its own calendar.
  `ChartMeta::bars_per_year(interval)` gives the calendar a chart's
  instrument type implies, and `FinanceError::is_not_served` tells a
  provider that does not serve the data from a failed fetch.
- `RebalanceMode` is `AllocationMode`, and `PortfolioConfig::rebalance`,
  field and builder method, is `allocation`. The JSON key stays
  `rebalance`. Every mode sizes a position once, at entry (#1101).
- `WalkForwardConfig.grid` is private; keep your own copy of the
  `GridSearch`. `WalkForwardConfig::run` with `step_bars` below
  `out_of_sample_bars` is `InvalidParameter`, and `run_with_benchmark`
  and `Ticker::backtest_with_benchmark` are `InvalidParameter` when the
  benchmark shares no time span with the candles. `MonteCarloMethod`
  gains `Bootstrap` (#1101).
- `StrategyContext::indicator_at(name, i)` for a bar after the current one
  is `None` where it returned the future value (#1088).
- An order on the wrong side of its signal is an error:
  `OrderType::SellLimit` or `SellStop` on a long signal, or a `Buy*` order
  on a short, returns `BacktestError::InvalidParameter { param:
  "order_type" }` where it filled as an entry. `PortfolioEngine::run`
  returns the same for any non-market `order_type`, which it filled at the
  next open, and `InvalidParameter` for duplicate symbols, an empty or
  unsorted series, custom weights that fund no symbol and
  `max_total_positions(0)` (#1088).
- An indicator that has too few bars for any value returns
  `IndicatorError::InsufficientData` where it returned a series of
  `None`: `sma`, `ema`, `coppock_curve`, `stochastic`, `stochastic_rsi`,
  `parabolic_sar` and `balance_of_power`. A backtest whose SMA or EMA is
  longer than its candle history fails with that error where it ran with
  no signals. `choppiness_index` with a period below 2 is
  `InvalidParameter` (#1103):

```rust
// 3.4
let sma_200 = sma(&closes, 200)?; // all None when closes.len() < 200

// 4.0
let sma_200 = match sma(&closes, 200) {
    Ok(values) => values,
    Err(IndicatorError::InsufficientData { .. }) => vec![None; closes.len()],
    Err(e) => return Err(e.into()),
};
```
- `Strategy::setup` returns `Result<()>` and `Strategy::on_candle` returns
  `Result<Signal>`; an error ends the run with that error and no partial
  result, for every symbol in a portfolio run. `Signal::scale_in`,
  `Signal::scale_out` and `Position::partial_close` return `Result` and
  reject an out-of-range or non-finite fraction where they clamped it.
  `scale_in` and `scale_out` take `(timestamp, price, fraction)` where the
  fraction came first. The bracket builders `stop_loss`, `take_profit` and
  `trailing_stop` on `Signal` return `Result<Signal>` and reject a rate
  outside the ranges below, where they took its absolute value.
  `EnsembleStrategy::add` returns `Result` for the same reason, and
  `EnsembleStrategy::build` is removed (#1060, #1076):

```rust
// 3.4
impl Strategy for MyStrategy {
    fn on_candle(&self, ctx: &StrategyContext) -> Signal {
        Signal::scale_in(0.25, ctx.timestamp(), ctx.close())
    }
}
let ensemble = EnsembleStrategy::new("mix")
    .add(SmaCrossover::new(10, 50), 0.6)
    .build();

// 4.0
impl Strategy for MyStrategy {
    fn on_candle(&self, ctx: &StrategyContext) -> Result<Signal> {
        Signal::scale_in(ctx.timestamp(), ctx.close(), 0.25)
    }
}
let ensemble = EnsembleStrategy::new("mix").add(SmaCrossover::new(10, 50), 0.6)?;
```

- `BacktestConfig::max_positions`, with the builder's `max_positions()` and
  `unlimited_positions()`, is removed; no engine read it.
  `PortfolioConfig::max_allocation_per_symbol` and its builder method are
  `max_symbol_fraction`. The parameter fields of the prebuilt strategies
  (`SmaCrossover`, `RsiReversal`, `MacdSignal`, `BollingerMeanReversion`,
  `SupertrendFollow`, `DonchianBreakout`) are private and read through
  getters: `SmaCrossover::fast_period` and `slow_period` are `fast()` and
  `slow()`, and `exit_at_middle` reads as `exits_at_middle()` (#1060).
- Four backtest enums serialize differently, so stored JSON must be
  rewritten (#1060):

| Type | 3.4 JSON | 4.0 JSON |
|---|---|---|
| `OptimizeMetric` | `"SharpeRatio"` | `"sharpe_ratio"` |
| `RebalanceMode`, now `AllocationMode` | externally tagged, PascalCase | `{"type": "equal_weight"}`, `{"type": "custom_weights", "weights": {..}}` |
| `MonteCarloMethod` | externally tagged, PascalCase | `{"type": "block_bootstrap", "blockSize": 3}` |
| `ParamValue` | `{"Int": 10}`, `{"Float": 0.5}` | `10`, `0.5`; a whole number without a decimal point reads as `Int`, so compare through `as_float()` |

- `Ticker::backtest`, `Ticker::backtest_with_benchmark` and
  `Tickers::backtest` record a failed dividend fetch in
  `BacktestResult.diagnostics`, per symbol for `Tickers`. 3.4 ran without
  dividend income and said nothing (#1060).
- Duration metrics carry their unit, in Rust, JSON, GraphQL and frames
  (#1042):

| 3.4 | 4.0 |
|---|---|
| `max_drawdown_duration: i64`, a bar count | `max_drawdown_bars: usize` |
| `avg_trade_duration`, `avg_win_duration`, `avg_loss_duration` | `avg_trade_duration_secs`, `avg_win_duration_secs`, `avg_loss_duration_secs` |
| `max_idle_period` | `max_idle_secs` |

- Parameter maps are `BTreeMap<String, ParamValue>` where they were
  `HashMap`: `OptimizationResult.params`, `ParetoPoint.params`,
  `WindowResult.optimized_params` and the factory closure every optimizer,
  walk-forward and Pareto run takes. `SignalMetadata.indicators` is a
  `BTreeMap<String, f64>`. Keys now iterate and serialize in sorted order
  (#1042).
- The condition structs `StopLoss`, `TakeProfit`, `HeldForBars`,
  `TrailingStop` and `TrailingTakeProfit` are `#[non_exhaustive]`; build
  them through the condition functions (#1076).

**Results that change**

Code that ran on 3.4 can fail or report different numbers on 4.0 with no
change on your side. Each entry says what moved.

- `BacktestConfig` is validated before a run, in `BacktestEngine::run`,
  grid search, Bayesian search and walk-forward. A stop-loss or
  trailing-stop rate must be in `(0, 1]`, and a take-profit or
  trailing-take-profit rate finite and above 0. `Some(0.0)` ran on 3.4 and
  is an error now (#1076).
- `between(low, high)` is true at both bounds, so a condition such as
  `rsi(14).between(30.0, 70.0)` also holds at exactly 30 and 70 (#1076).
- A prebuilt strategy with contradictory parameters fails in `setup`
  where it ran and traded nothing or nonsense: `SmaCrossover` with
  `fast >= slow`, `RsiReversal` with thresholds out of order or NaN, and
  a Bollinger or Supertrend multiplier at or below 0 (#1076).
- Indicator functions reject parameters they used to compute with: a
  zero, negative, NaN or infinite `std_dev`, `multiplier`, `sigma`, `step`,
  `max` or `deviation_rate`, an ALMA `offset` outside `0..=1`, and a
  Parabolic SAR `max` below `step`. Each is
  `IndicatorError::InvalidParameter`, and a backtest that uses one fails
  when its indicators are computed (#1077).
- A Yahoo price tick with a zero size, volume, supply or market cap
  decodes that field to `None`, and an unknown session code is `None`
  where it read as pre-market. A Massive snapshot no longer sets
  `market_hours`. Alert price conditions (`PriceAbove`, `PriceBelow`,
  `CrossesAbove`, `CrossesBelow`) skip a tick whose price is zero;
  `PriceBelow` and `CrossesBelow` used to fire on such heartbeats (#1079).
- Risk figures change where 3.4 approximated. The normal quantile is
  computed (Wichura's AS241) where it was read from a step table, so a
  confidence between the table's steps no longer uses the step below it:
  parametric VaR at 0.97 used the 0.95 z-score of 1.645 and now uses
  1.881, and 0.9999 used the 0.999 value. Historical VaR picks the same
  tail rank at every confidence, where float error moved it by one
  observation at some levels. `Ticker::risk` pairs benchmark returns by
  date, where a benchmark with a missing bar gave no beta or one computed
  on shifted days (#1083).
- `ChartMeta.gmt_offset` is populated; it was always `None` (#1083).
- Alpha Vantage returns what was asked for or an error. Dividends and
  splits are parsed, where they came back empty. Intraday timestamps are
  read as US Eastern, where they were read as UTC. A chart honours its
  range and interval, an unknown symbol is an error where it was a
  zero-filled quote, and options come from the historical chain, with
  `NotSupported` when no expiration is given. A spent daily quota is
  `RateLimited` with a 24 hour hint, and a premium-only `outputsize=full`
  is `NotEntitled` (#1087).
- For every provider, a `RateLimited` hint longer than
  `RetryPolicy::max_retry_after` (300 seconds by default) returns the
  error at once, so dispatch moves to the next provider. It used to sleep
  (#1087).
- URL path segments built from a symbol or id are percent-encoded, and a
  Yahoo error no longer carries the request URL. The Senate trades
  scraper starts Chromium with its sandbox; a non-root process that
  cannot start the sandbox needs `FINANCE_QUERY_CHROMIUM_NO_SANDBOX=1`,
  where it ran unsandboxed (#1082).
- `ScreenerResults::last_updated` is epoch seconds where it was
  milliseconds: JSON `lastUpdated` reads `1747133602` where it read
  `1747133602605` (#1077).
- Backtest fills follow the bar that fills them (#1088):
  - The first equity point is the starting capital. A $10,000 long
    signalled at a close of 100 and filled at the next open of 110 read
    9,090.91 there and reads 10,000.00.
  - A bar that opens beyond a stop or target exits at the open: a long
    with a 95 stop and a 110 target, on a bar opening at 112 with a low of
    90, exits at 112.00 where it exited at 95.00.
  - A dividend whose ex-date is the bar that filled the entry pays
    nothing, and one on the bar that filled the exit pays.
  - A limit order fills at its limit with no slippage: a buy limit at 98
    with 1% slippage fills at 98.00 where it filled at 98.98.
  - A portfolio's `max_leverage_used` counts a position opened and closed
    on one bar, and a portfolio run gives bit-identical results whatever
    the order of its symbols.
- Backtest analysis changes with the metric fixes (#1101). Walk-forward
  out-of-sample windows trade from their first bar, with the warmup bars
  before the window as lookback. `by_year` and `by_month` periods open at
  the previous period's last bar and measure drawdown from their own peak,
  and `by_day_of_week` compounds only that weekday's bars. A benchmark is
  compared over the span both series share, bar by bar at the coarser
  series' period. Monte Carlo leaves paths with an undefined Sharpe or
  profit factor out of those distributions and counts them in
  `undefined_sharpe_paths` and `undefined_profit_factor_paths`.
  `BacktestResult::summary` prints `n/a` where it printed `unbounded`.
- Indicator values follow their published definitions (#1103):
  - `warmup_bars` is the first bar where every output is defined, plus
    one, so backtest warmups move: RSI(14) 14 to 15, ADX(14) 14 to 28,
    DEMA(20) 20 to 39, TEMA(20) 20 to 58, MACD(12,26,9) 35 to 34 and
    Stochastic(14,3,3) 20 to 18, among others.
  - Aroon looks back over the current bar and `period` prior bars, and
    Parabolic SAR stays outside the two prior bars and reverses when price
    reaches it, so both lines change.
  - MFI no longer flips sign from rounding residue, Coppock is `None` for
    a window holding a ROC over a zero price, `sma` and `vwma` are `None`
    only for windows holding a NaN or infinite input where every later
    value was NaN, and `atr` accepts exactly `period` bars.
- Yahoo charts are checked before the request. An intraday interval and
  range Yahoo does not keep (1m beyond 5d, other sub-hour intervals beyond
  1mo, 1h beyond 2y) is `InvalidParameter` naming `range`, where it was
  Yahoo's 422; `YearToDate` is allowed while the elapsed days fit the
  interval's lookback. `Ticker::chart_range` and `Tickers::charts_range`
  with a `start` more than 30 days back on 1m, 60 days on other sub-hour
  intervals or 730 days on 1h are `InvalidParameter` naming `start`, and a
  1m span over 8 days names `range`. `Chart.range` is set on Yahoo charts
  where it was `None` (#1104, #1112).
- Yahoo `key_metrics_ttm` and `ratios_ttm` are computed over the trailing
  twelve months where they used the last fiscal year. Ratios built on an
  averaged balance are `None` when no quarterly balance sits 350 to 380
  days before the period end, and a symbol with no statements returns the
  quote-derived fields where it returned `SymbolNotFound` (#1104).
- `Tickers` batches (#1102):
  - Symbols match case-insensitively: a quote Yahoo returns as `BRK-B`
    for a request of `brk-b` lands in `quotes` where it landed in
    `errors`, and `Tickers::quote` and `Tickers::chart` find it.
  - `Tickers::sparks` sends groups of 20 symbols, so a request of more
    than 20 returns them all, with only a failed group's symbols in
    `errors`.
  - `Tickers::quotes` returns `RateLimited` or `AuthenticationFailed` when
    every routed quote provider fails that way, where it fell back to one
    request per symbol.
  - `dividends`, `splits` and `capital_gains` honour the handle's cache
    setting.
- `Market::sector_performance` returns the error when every Yahoo sector
  fails, where it returned an empty list, and
  `sector_performance_history` returns the error from a failed sector
  chart and `InvalidParameter` for a limit of 0 (#1102).
- FMP charts at intervals FMP does not serve (2m, 90m, 5d, 1wk, 1mo, 3mo)
  and 1m charts over three or more days are `NotSupported`, so the next
  routed provider answers; FMP returned daily candles under the requested
  interval or a partial window. Daily charts return the whole range where
  they stopped at 5,000 rows, and daily timestamps are midnight New York
  where they were midnight UTC. An unknown symbol is `SymbolNotFound`
  where it was a quote of `None` fields. A spent daily allowance is
  `RateLimited` with a 24 hour hint, and HTTP 402 and a 403 that is not a
  key error are `NotEntitled` (#1092).
- Crypto (#1093, #1100):
  - CoinGecko symbols are uppercase: `"btc"` is `"BTC"`.
  - Kraken `volume_24h` is in the quote currency, about 264.5 million USD
    where it was about 5,701 BTC, and Alpha Vantage `volume_24h` is
    `None`, where it was in the base asset.
  - CoinGecko charts serve `ThirtyMinutes` over the last day and `OneDay`
    up to 30 days, built from 4-hour bars into UTC days and stamped at bar
    open; every other request is `NotSupported`. Kraken `OneMonth` is
    `NotSupported`.
  - Binance and Kraken resolve hyphenated ids such as `avalanche-2`, and
    an id with no ticker such as `usd-coin` is `NotSupported`. Binance
    returns the newest 10,000 bars of a longer range, and `YearToDate`
    starts on January 1 UTC where it started 365 days back.
- EDGAR (#1094, #1107):
  - `edgar::search` pages past 100 hits up to `limit`; a `limit` of 0 or
    above 10,000, or an `offset` of 10,000 or more, is `InvalidParameter`.
  - `insider_trades` reads each filing under the issuer's CIK, skips a
    filing it cannot read and fails only when every filing does or on a
    rate block, authentication or network error. Holdings, risk factors
    and sections of a filing made through an agent are found where they
    were `SymbolNotFound`.
  - `InsiderTrade.shares` is `None` where it held a dollar total, and
    `InstitutionalHolding.value` is in dollars for 13F filings made
    before 2023-01-03, where it was in thousands. `FailToDeliver`
    carries SEC's description in `description` where it was in `name`.
  - SEC's request-rate block is `RateLimited` with a 600 second hint
    where it was `AuthenticationFailed`. `BRK.B`, `BRK/B` and `BRKB`
    resolve to `BRK-B`.
  - `Ticker::press_releases` from EDGAR returns the readable releases
    when one 8-K is missing, and `FinanceError::Provider` when every one
    is, where it returned `SymbolNotFound`.
- Treasury, Nasdaq, congress and COT data (#1095):
  - TIPS, FRN and cash management bill auctions report `TIPS`, `FRN` and
    `CMB`, and the `Bill`, `Note` and `Bond` filters leave them out.
    `upcoming_auctions()` leaves out auctions dated before today.
  - `TreasuryAuctionQuery::limit` 0 or above 1,000, FRED search limits 0
    or above 1,000 and GDELT news limits 0 or above 250 are
    `InvalidParameter` where they were clamped. A World Bank series id for
    `all` countries or a `;`-joined list is `InvalidParameter`.
  - A Nasdaq calendar range where every request fails is an error where
    it was an empty list. Congressional trades return the other source's
    rows when one source fails, and House `S (partial)` rows read
    `SalePartial`.
  - The local market calendar no longer marks 2021-12-31 and 2027-12-31
    closed.
- Streams (#1099, #1108): a Yahoo tick with a zero price has `price:
  None`. On Massive, a zero price is no value on stocks, options, crypto
  and forex and is kept on futures and indices, and negative prices are
  kept. A trade with no price emits no update, a quote that prices a side
  at 0 clears that side, a stocks quote that omits a side clears it, and
  `price` follows the midpoint of each two-sided quote until the first
  trade. `day_volume` and `open_price` come from the aggregate's day
  totals.
- Backtest and risk figures follow the standard definitions (#1109):
  - Buy-and-hold and benchmark returns, alpha, beta, tracking error and
    information ratio are computed on a total-return index that reinvests
    dividends at the ex-date close. `Ticker::backtest_with_benchmark`
    fetches the benchmark's dividends. A bar whose close is zero or not
    finite holds the index for that bar.
  - A run without a config annualizes on the charted instrument's
    calendar: crypto on 365 days of 24 hours (8760 hourly bars a year,
    where it was 1638) and forex on 260 days of 24 hours (6240), in
    `Ticker::backtest`, `backtest_with_benchmark`, `Tickers::backtest`,
    `Ticker::risk` and the hosted backtests. Massive (`X:`, `C:`, `I:`),
    CoinGecko and the crypto and forex handles report the instrument
    type; Alpha Vantage and FMP charts use the exchange calendar.
  - Tracking error, information ratio and Jensen's alpha annualize on the
    sparser of the symbol's and the benchmark's calendars, 252 for daily
    crypto against an equity index. A portfolio annualizes each symbol on
    its own calendar and the portfolio metrics on the calendar the
    symbols share, or on the measured rate of their combined bars.
  - `recovery_factor` is net profit over the largest drawdown, both in
    currency. `tail_ratio` interpolates its percentiles. Sortino divides
    the downside sum by n. Jensen's alpha is the annualized intercept of
    the excess-return regression, so a 2x levered benchmark has alpha 0.
  - A take-profit fills at its level or better after slippage and the
    spread. A single-symbol run stops when equity reaches zero at a valid
    close, after that bar's stops, and the curve stays at zero through the
    last bar, so `max_drawdown` stays within 0 to 1.
  - Portfolio trades are ordered by exit time, so streaks follow exit
    order, and `max_idle_secs` counts overlapping positions as held.
  - Monte Carlo moves equity by each trade's P&L over the equity realised
    just before it exited, sums currency P&L for its profit factor, stops
    returns at -1 and keeps a path at zero once it gets there.
  - Massive dividend amounts are split-adjusted to match its bars,
    counting only splits already executed.
  - A backtest records no dividend diagnostic when no routed provider
    serves dividends, for the symbol or the benchmark. A fetch that fails
    still records one.
- The calendar (#1115): `providers.calendar().holidays()` with no
  `CALENDAR` route returns the local NYSE and NASDAQ holidays where it was
  `NotSupported`, and on February 29 the default range runs 12 months
  where it was empty.

**Statements**

- Statement metric keys are one snake_case vocabulary across providers, built
  from Yahoo's names with Yahoo's signs: `TotalRevenue` and `totalRevenue`
  become `total_revenue`. This reaches the library, `/v2/financials`,
  GraphQL, MCP and the SDKs, and the `metrics` filter matches exactly, so
  `?metrics=TotalRevenue,NetIncome` becomes
  `?metrics=total_revenue,net_income`. Keys with no shared name keep the
  provider's name in snake_case (#784).
- Statement frames name metrics in snake_case and type `date` as `Date`
  (#758).

**DataFrames**

- Time columns are typed. Epoch `i64` and string date columns become `Date`
  or `Datetime(us, UTC)` across quotes, charts, dividends, splits, backtest
  equity and trades, streams, filings, economic, corporate and discovery
  frames. Filter with a typed literal (#759, #762, #764):

```rust
let cutoff = lit((Utc::now() - Duration::days(30)).timestamp_micros())
    .cast(DataType::Datetime(TimeUnit::Microseconds, Some(TimeZone::UTC)));
df.lazy().filter(col("timestamp").gt_eq(cutoff));
```

- Closed sets are `Enum` columns with lowercase snake_case values (`call`,
  `long`, `mutual_fund`, `quarterly`) instead of strings in each frame's own
  spelling. Cast to `String` to read them as text. Provider columns are
  `Categorical`. Frames no longer change shape with Cargo features:
  `CalendarEvent` always has `name` and `release_id`, and news frames always
  have the sentiment columns, null when the feature is off (#903).
- Chart and options frames lead with a `symbol` column, and daily or longer
  chart frames add an exchange-local `date` next to the UTC `timestamp`.
  Option-only and crypto-only stream columns are null for other quote
  types (#900).
- Stream frames: `id` and `contract_symbol` are `symbol`, `time` is
  `timestamp`, `underlying` is `underlying_symbol`, `expire_date` is an
  `expiration` `Date`, and size and volume columns are `f64`. Alert frames
  lead with `symbol`, drop `update_id`, and `update_time` is
  `update_timestamp` (#900).
- Column renames (#779, #904, #1030, #1031):

| 3.4 | 4.0 |
|---|---|
| `timestamp_ms` (`StockBar`) | `timestamp` |
| `governance_epoch_date`, `compensation_as_of_epoch_date`, `epoch_grade_date` | `governance_date`, `compensation_as_of_date`, `grade_date` |
| `first_trade_date_epoch_utc` | `first_trade_date` |
| `date` on yearly and quarterly financials and earnings | `year`, `quarter` |
| `earnings_earnings_*`, `aroon_aroon_*` | `earnings_*`, `aroon_*` |
| `bull_bear_power_bull_power`, `bull_bear_power_bear_power` | `elder_ray_bull_power`, `elder_ray_bear_power` |
| `week_52_change`, `sand_p_52_week_change` | `fifty_two_week_change_percent`, `sp500_fifty_two_week_change_percent` |
| `average_volume10days`, `average_daily_volume10_day`, `average_daily_volume3_month` | `average_volume_10d`, `average_daily_volume_10d`, `average_daily_volume_3m` |
| `price_to_sales_trailing12_months`, `gmt_off_set_milliseconds` | `price_to_sales_ttm`, `gmt_offset_ms` |
| `address1` to `address3`, `sector_disp`, `industry_disp`, `volume24_hr` | `address_line1` to `address_line3`, `sector_display`, `industry_display`, `volume_24h` |
| `pct_held`, `pct_change`, `surprise_pct` | `held_percent`, `change_percent`, `surprise_percent` |
| Columns ending `ytd_return_pct`, `five_yr_avg_return_pct` | The same ending `ytd_return_percent`, `five_yr_avg_return_percent` |
| `change_1d_percent`, `change_7d_percent` (`ProtocolTvl`) | `change_percent_1d`, `change_percent_7d` |
| `macd_macd` | `macd_line` |
| `supertrend_trend`, a string | `supertrend_is_uptrend`, a boolean |

  `SecFiling.epoch_date` is gone from the frame.
- `EconomicSeriesMatch` frames type `frequency` as an `Enum` column, the
  `DefaultKeyStatistics` columns that held JSON are `f64` or `i64`, and
  `TopHoldings` frames add six `bond_holdings_*` columns. `Spark` frames
  and chart metadata frames type `interval`, `range` and
  `data_granularity` as `Enum` columns where they were strings (#1031).
- `SparkData` frames order their columns `close`, `timestamp`, `symbol`.
  Select by name, not position (#798).
- Batch frames follow the requested symbol order instead of sorting by
  symbol (#745).

**REST, GraphQL and MCP**

- Each rename and unit change above applies to the matching route, field and
  tool parameter on all three surfaces, without aliases.
- The provider id in responses is `massive` where it was `polygon`. A
  `provider` parameter accepts both.
- Crypto and auction keys follow the library: `currentPrice`,
  `priceChangePercentage24H` and `totalVolume` are `price`,
  `changePercent24h` and `volume24h`; `intRate` and `offeringAmt` are
  `interestRate` and `offeringAmount` (#988).
- The MCP `run_backtest` tool returns its metrics, trades and equity points
  with camelCase keys (#991), and names the strategy `strategyName` where
  the key was `strategy` (#1030).
- `POST /v2/backtest/{symbol}` and GraphQL `backtest` take a prebuilt
  strategy as `strategy: {id, params}` and the execution settings in a
  separate `config`, where `strategy` was the id and one `params` object
  held both: `{"strategy": {"id": "sma_crossover", "params":
  {"fastPeriod": 5}}, "config": {"initialCapital": 25000}}`. GraphQL
  `GqlBacktestParams` is split into `GqlStrategyParams` and
  `GqlBacktestConfig`. On REST a body with an unknown or misplaced field,
  the 3.4 body included, answers 400; a body that did not parse answered
  422. MCP keeps its flat arguments (#1030).
- Backtest trades and signals report `side` and `direction` in lowercase
  (`long`, `scale_in`); in GraphQL they are the enums `GqlPositionSide` and
  `GqlSignalDirection`. The GraphQL type `GqlSuperTrendData` is
  `GqlSupertrendData` (#1030).
- `POST /v2/screeners/custom` takes `filter`, a tree of `and` and `or`
  nodes over `{field, op, value}` leaves, with `sort: {field, order}` and
  `columns`, where it took `filters`, `sortField` and `sortType`. Fields
  use their camelCase names, and a Yahoo key such as `intradaymarketcap`
  is a 400 that points at `GET /v2/screeners/fields`. The response is
  `rows[].quote`, `rows[].values` and `rows[].categories` with `total`,
  `offset`, `size` and `skipped`, where it was `quotes` (#1016, #1029).

```json
{"quoteType": "equity", "size": 25,
 "sort": {"field": "marketCap", "order": "desc"},
 "filter": {"and": [
   {"field": "region", "op": "is", "value": "us"},
   {"field": "avgVolume3m", "op": "gt", "value": 500000}]}}
```

- GraphQL `customScreener` takes the same input: `sort` and `filter`
  replace `sortAscending`, `sortField` and `filters`, `GqlFilterCondition`
  is removed, and `quoteType` and `sort.order` are the enums
  `GqlScreenerQuoteType` and `GqlSortOrder`. It returns
  `GqlCustomScreenerResults`, which has no `pageInfo`; page with `offset`
  and `total` (#1016, #1029).
- GraphQL `GqlScreenerResults`, the predefined `screener` result, drops
  `pageInfo`, which it always returned as `null`. Page with the new
  `offset` argument and `total` (#1016, #1029).
- Alert events on `/v2/stream` and GraphQL `GqlAlertEvent` drop `symbol`,
  `price`, `changePercent` and `time`; read them from `update` (#740).
- The predefined screener's `type` reads `most-actives` where it read
  `MOST_ACTIVES`. GraphQL `screener(type: ..)` is `screener(screener: ..)`,
  and the MCP `screener` tool names its parameter `screener` where it was
  `screener_type` (#1029).
- Holder rows use `heldPercent` and `changePercent` for `pctHeld` and
  `pctChange`, option contracts `changePercent` for `percentChange`, and
  protocol TVL `changePercent1d` and `changePercent7d` for
  `change1DPercent` and `change7DPercent`. A market time's `status` reads
  `REGULAR` or `CLOSED` where it read `open` or `closed`. GraphQL
  `industry` rejects a slug outside `Industry` with `Invalid industry`
  (#1031).
- The market calendar's economic detail reads `changePercent` where it read
  `changePercentage`, and a feed entry reads `link` and `publishedAt`, a
  number of epoch seconds, where it read `url` and `published`; the MCP
  `get_feeds` default fields follow. GraphQL `earningsTranscript(quarter:)`
  and `transcript(quarter:)` reject a quarter outside `Q1` to `Q4`, and
  `instrumentType` reads `UNKNOWN` for a type the library does not know
  (#1041).
- The indicator summary reads `elderRay` where it read
  `bullBearPower` or `elderRayIndex`, and GraphQL drops
  `GqlBullBearPowerData` for `GqlElderRayData` (#1042, #1077). Backtest
  metrics read `maxDrawdownBars`, `avgTradeDurationSecs`,
  `avgWinDurationSecs`, `avgLossDurationSecs` and `maxIdleSecs`, and
  `profitFactor`, `calmarRatio`, `omegaRatio` and `tailRatio` are
  nullable: `Float` where they were `Float!` (#1042). `sharpeRatio`,
  `sortinoRatio`, `kellyCriterion`, `recoveryFactor` and `martinRatio` are
  nullable too, as are `omegaRatio` and `kellyCriterion` on the risk
  summary (#1048). The risk summary reads `sharpeRatio`, `sortinoRatio`,
  `calmarRatio`, `kellyCriterion` and `omegaRatio` where it read `sharpe`,
  `sortino`, `calmar`, `kelly` and `omega`, and its six VaR and CVaR fields
  are nullable (#1083). `sqn` is nullable, and `tailRatio` is `null` for fewer
  than 2 trades (#1060).
- A market holiday entry's `status` reads `CLOSED` or `EARLY_CLOSE`, and a
  market status entry reports the session in `marketState` where it used
  `status` (#1047).
- News items read `image` where they read `img`, on `/v2/news`,
  `/v2/news/{symbol}`, `/v2/crypto/news`, `/v2/forex/news`,
  `/v2/gdelt/news/{symbol}`, GraphQL `GqlNews` and the MCP news tools
  (#1058).
- On `POST /v2/screeners/custom` and GraphQL `customScreener`, `total` is
  nullable (`Int` where it was `Int!`): it is `null` when Yahoo sends no
  total, where it read `0`. `shortName` and `exchange` on a screener quote
  are nullable too. The request key stays `size` (#1059).
- `GET /v2/transcripts/{symbol}`, `/v2/transcripts/{symbol}/all`, GraphQL
  `transcript` and `transcripts`, and the MCP `get_transcripts` tool return
  the same flat transcript as `/v2/earnings-transcript/{symbol}`:
  `symbol`, `quarter`, `year`, `date`, `title`, `url` and `text`. The
  `transcriptContent` and `transcriptMetadata` trees are gone, with
  `s3Url`, `transcriptId`, `eventId`, `companyId`, `version`, `isLatest`,
  `updated`, `eventType`, `transcriptType`, `numberOfSpeakers` and
  `speakerMapping`. GraphQL and MCP page through `paragraphs`, each with
  the speaker's `speaker`, `role` and `company` where it had an integer
  index; REST returns the whole-call `text` only, as before.
  `/v2/earnings-transcript/{symbol}`, `earningsTranscript` and
  `get_earnings_transcript` gain `title` and `url` (#1062).

```json
// 3.4, GET /v2/transcripts/{symbol}
{"transcriptContent": {"companyId": 1, "eventId": 2, "version": "1.0.0",
  "speakerMapping": [{"speaker": 0, "speakerData": {"company": "Apple", "name": "Tim Cook", "role": "CEO"}}],
  "transcript": {"numberOfSpeakers": 12, "text": "..."}},
 "transcriptMetadata": {"date": 1761858000, "fiscalPeriod": "Q4", "fiscalYear": 2025, "title": "Q4 2025"}}

// 4.0
{"symbol": "AAPL", "quarter": "Q4", "year": 2025, "date": "2025-10-30", "title": "Q4 2025",
 "url": "https://finance.yahoo.com/quote/AAPL/earnings/...", "text": "..."}
```

- A date argument that is not a valid date is a 400: `asOf` on
  `fredSeries`, `startDate` and `endDate` on `edgarSearch`, and an options
  `date` that is neither a date nor a valid timestamp. A blank value still
  means the argument was not given (#1061).
- Option expirations are `YYYY-MM-DD` strings: `expirationDates`,
  `expirationDate` and a contract's `expiration` read `"2026-07-20"` where
  they read `1784505600`. The options `date` argument on `/v2/options`,
  GraphQL `options` and `optionsBatch`, and the MCP `get_options`
  `expiration` take the same string; REST and GraphQL still accept epoch
  seconds sent as a string, so a GraphQL `Int` literal must be quoted.
  `contractSize` is removed from option contracts (#1084).
- EDGAR `filingDate` and `reportDate` are nullable in GraphQL and are
  `null` in REST and MCP output where they were `""`. EDGAR leaves the
  report date blank for many form types (#1063).
- `from` and `to` on the market calendar that are not dates are a 400. A
  blank value keeps its default (#1064).
- An EDGAR filing's `size`, `primaryDocument` and `primaryDocDescription`
  are nullable. A CIK is a
  JSON number where it was a string, and GraphQL
  `GqlEdgarSubmissions.cik` and `GqlExecutiveCompensation.cik` are `Int`
  where they were `String`. GraphQL `edgarSearch` rejects a `size`
  outside 1 to 100 (#1080, #1094).
- Fields that held a date-time string are epoch seconds: a press
  release's `publishedAt` replaces `date`, a market time's `open`, `close`
  and `time` are numbers, sector and industry research `reportDate` is a
  number, and GraphQL `GqlResearchReport.reportDate` is an `Int` of
  seconds where it was `EpochMillis`. A market calendar entry gains `time`
  (#1080).
- News items' `source` and `image` are nullable, and `time` is gone; read
  `publishedAt` (#1080).
- `marketSummary` `regularMarketTime` is a number of epoch seconds where it
  was a `{raw, fmt}` object, and `spark` is removed. Search quotes drop
  `isYahooFinance`, `dispSecIndFlag` and `score`. A listing's or symbol
  detail's `delistedUtc` string is `delistedAt`, a number of epoch seconds
  (#1102).
- Backtest metrics `annualizedReturn`, `winRate`, `avgTradeReturn`,
  `avgWinReturn`, `avgLossReturn`, the three duration averages,
  `largestWin`, `largestLoss` and `expectancy` are nullable. A server
  backtest whose dividend fetch fails runs without dividends and records
  it in `diagnostics` (#1101).
- Treasury auctions read `highDiscountRate`, `competitiveAccepted`,
  `noncompetitiveAccepted` and `federalReserveAccepted`, index changes
  `addedSymbol` and `removedSymbol`, and an exchange's `suffix` is `null`
  where it was `"N/A"`. `GET /v2/cftc/cot/{symbol}` and GraphQL
  `commitmentsOfTraders` take `from` and `to`, and
  `marketAndExchangeName` and `cftcContractMarketCode` are nullable. A
  treasury auction `count` of 0 is a 400 (#1095).
- Crypto coin `symbol` values are uppercase, and a `count` of 0 is a 400
  (#1093).
- `GqlPriceUpdate.price` is `Float`, `null` on a tick with no price, and a
  stream tick leaves `price` out. A trade tick's `size` is `null` for a
  print without one (#1099, #1108).
- An indicator error answers 400 `BAD_REQUEST` where it answered 500
  `INTERNAL_ERROR`, and a provider with no API key configured answers 501
  `NOT_SUPPORTED` where it answered 400 `BAD_REQUEST` (#1110).
- Calendar events read `releaseId`, a number, where they read `seriesId`,
  a string; GraphQL `GqlEconomicReleaseEvent.seriesId: String!` is
  `releaseId: Int!`. `isEstimate` on earnings events is nullable and
  carries Yahoo's flag where it was always `true`, and IPO `actions` read
  lowercase (#1106).
- Backtest and risk responses read `martinRatio` where they read
  `serenityRatio` and `ulcerIndexPercent` where they read `ulcerIndex`.
  Backtest metrics gain `annualizedVolatility` and `payoffRatio`, and a
  hosted backtest annualizes on the charted symbol's calendar (#1109).
- Cached statements are keyed `financials-v2`, so none are served under the
  old metric names after a deploy (#784).
<!-- /soothfast:notes -->

### 💥 Breaking changes

- backtesting: Standard metric definitions, total-return benchmark (#1109)
- Calendar release ids, earnings time, IPO status, holiday hours (#1106)
- Tickers::similar_symbols, unrouted local holiday calendar (#1115)
- Tickers connection setters and Yahoo intraday date ranges (#1112)
- Error provider on Http/Json, categories, missing-key variant (#1110)
- streaming: Absent trade size, Massive zero prices and day totals (#1108)
- Tickers batch fixes and typed market and search models (#1102)
- Ticker builder, Yahoo chart ranges and TTM period (#1104)
- backtesting: Correct metrics, walk-forward and period analysis (#1101)
- edgar: Search CIK, paging and silent empty results (#1094)
- streaming: Option for PriceUpdate price (#1099)
- Indicator warmup, edge cases and Aroon/SAR definitions (#1103)
- Correct treasury, nasdaq, congress and cot data (#1095)
- alphavantage: Leave base-asset crypto volume out (#1100)
- Option dates as YYYY-MM-DD, quote and chart model shapes (#1084)
- Crypto provider units, coin ids and served intervals (#1093)
- Row-built EDGAR filings, typed dates, News.published_at (#1080)
- Backtest fill rules, dividend timing and indicator store (#1088)
- fmp: Correct chart data, errors and quotes (#1092)
- alphavantage: Correct wrong data, error mapping and calendar range (#1087)
- risk: Option risk fields, exact quantiles, aligned benchmark (#1083)
- streaming: Option for absent PriceUpdate fields (#1079)
- Validate indicator parameters, align indicator and screener names (#1077)
- Explicit translation, calendar end date (#1078)
- Private stock requests, page metadata, provider id rules (#1081)
- Backtest exit-rate validation and ref naming (#1076)
- Align backtesting keys, wire format and validation (#1060)
- Type calendar and discovery dates (#1064)
- Type calendar dates on response models (#1063)
- Type the transcript call date (#1066)
- Return EarningsTranscript for all transcripts (#1062)
- Take NaiveDate in date parameters (#1061)
- Align risk, quote, news and accessor names (#1058)
- Remove screener sentinels and unify paging (#1059)
- Report skipped stream updates as Lagged (#1052)
- Report undefined alpha and beta as None (#1054)
- Report undefined tracking error as None (#1051)
- Type market holiday and session status (#1047)
- Report remaining unbounded ratios as None (#1048)
- Seal FinanceError variants behind constructors (#1039)
- Backtest config defaults, metric types and indicator API (#1042)
- Raise MSRV to 1.99 and refresh the Rust build image (#1043)
- Fallible stream constructors, typed enums, aligned names (#1041)
- Yield Result items from every stream (#1040)
- Align screener accessors and enforce limits (#1038)
- Public surface leftovers before 4.0 (#1031)
- Finish custom indicators and backtest types before 4.0 (#1030)
- Finish the screener API before 4.0 (#1029)
- Provider-neutral JSON for the Options model (#1028)
- Typed custom screener across library and server (#1016)
- CamelCase JSON for remaining models (#993)
- CamelCase JSON for every public model (#991)
- Name coingecko and defillama features after the provider (#990)
- Rename Polygon to Massive (#989)
- Finish typing FinanceError for 4.0 (#984)
- models: Finish the 4.0 sweep on wire names, enums and share counts (#988)
- Finish the provider contract before 4.0 (#986)
- Enum and API sweeps before 4.0 (#985)
- Hide ProviderSet and Routes from the public API (#982)
- models: Type quote_type, market_state and recommendation_key (#960)
- non_exhaustive upstream enums, ScreenerQuoteType, Frequency for estimates, epoch published_at (#956)
- models: Name wire-cased fields like their frame columns (#957)
- streaming: Finish PriceUpdate, add EpochMillis scalar (#951)
- Mark remaining public types non_exhaustive (#950)
- Rename StopLoss and TakeProfit pct, make 5y avg yield a fraction (#949)
- streaming: F64 volumes, Option for absent values, frame names (#924)
- error: Typed providers, durations, boxed sources, Stream (#926)
- Percent points, f64 volumes, plain frame column names (#904)
- Rename backtest *_pct fields to *_rate (#914)
- Closed sets as Enum columns, feature-independent frames (#903)
- Symbol keys, stream nulls and exchange-local dates in frames (#900)
- Make init! as strict as a struct literal (#812)
- Make candle volume an f64 (#808)
- Route core callers through ProviderSet (#807)
- Init! macro for non_exhaustive models (#806)
- Build spark frames with a columnar derive (#798)
- Canonical statement metric names across providers (#784)
- Typed-time column naming and check (#779)
- Polars 0.55 with streaming (#772)
- Typed core, backtest and stream time columns (#764)
- Typed Yahoo epoch columns (#762)
- Typed date columns for string date fields (#759)
- snake_case statement frames, Date column (#758)
- Store FormattedValue strings as Box<str> (#751)
- Input-ordered batch maps, sorted statement maps (#745)
- F64 streaming price fields (#740)
- Yahoo surprise_percent in percent points (#747)
- Backtest outputs as fractions (#741)

### ✨ Features

- edgar: Read filing archives under the issuer CIK (#1107)
- Add fund peer groups to the equity screener (#1024)
- Backtest JSON strategy specs over REST, GraphQL and MCP (#1019)
- Serializable strategy specs for backtests (#1013)
- Custom indicators and ref combinators for backtests (#1010)
- Add Yahoo industries and fund categories (#1021)
- Custom screener and field listing MCP tools (#1017)
- Make the provider traits a public contract (#967)
- Serve ten capability methods without features (#959)
- Endpoint overrides for Nasdaq and Alpha Vantage (#820)
- CoinGecko, FRED and EDGAR endpoint overrides (#803)
- Yahoo endpoint override and Providers::scope (#802)
- Calendar payload and COT market columns in frames (#795)
- Typed time attributes for ToDataFrame (#743)
- Public risk, quote and options helpers (#730)
- DataFrames for Vec, slices and remaining types (#726)
- DataFrames for series, sparks, facts and streams (#717)
- Nested row frames for DataFrame conversions (#714)
- DataFrame for remaining flat types (#709)
- DataFrame conversion for batch financials (#706)
- ToDataFrame trait impls for wrapper frames (#702)
- DataFrame for economic, markets, filings, corporate models (#700)
- DataFrame conversion for fundamentals (#683)
- DataFrame conversion for backtest results (#685)
- DataFrame conversion for batch responses (#681)
- ToDataFrame trait and derive coverage (#684)

### 🐛 Fixes

- massive: Chart ranges, dividends, news, errors and limits (#1091)
- Encode caller input in URLs, bound House PDF parsing (#1082)
- Server and MCP request limits, cache keys, input checks (#1086)
- server: Escape quote symbols and coin currency (#1074)
- Dead reference links, REST transcript spec, probe body (#1072)
- Reconnect after a Yahoo close frame (#1049)
- Bump SDK versions and doc snippets in make bump (#1046)
- Return errors for bad input across REST and MCP (#1033)
- Tolerate rounding in entry affordability (#1012)
- Run server backtests on the blocking pool (#1009)
- Allow an unrecovered drawdown in the risk probe (#1006)
- Fill Yahoo statement gaps from dataIdV2 codes (#1002)
- Derive Yahoo TTM EBITDA from EBIT and depreciation (#1005)
- server: Match GraphQL names of renamed fields to REST keys (#961)
- Close provider contract gaps for outside crates (#958)
- Read Treasury yields from the CSV archive (#925)
- probes: Skip CoinGecko probes on rate limits (#923)
- derive: Default cfg-gated fields in init! (#854)
- Build the hosted MCP image with backtesting (#777)
- Cap Loki retention at 48h, drop log noise (#778)
- Probe market holidays over a full year (#800)
- Keep columns on an empty FactConcept frame (#791)
- Case-fold batch cache keys, alert on bursts (#788)
- Error replies for bad feeds stream input (#776)
- Alert on rate-limit rejections, not traffic (#775)
- Pin session-dependent fields on quotes-batch (#774)
- Round-trip TopHoldings sector weightings (#752)
- Keep SymbolNotFound out of provider health (#756)
- Polygon timestamps in seconds (#737)
- Explicit TLS provider and bounded stream start (#731)
- Point bench covers at the code they run (#725)
- Yahoo quote and FRED calendar parsing (#710)
- Skip undated Polygon statement rows (#705)

### ⚡ Performance

- server: Compile GraphQL resolvers once (#945)
- server: Keep FMP bench off the rate limiter (#937)
- Gate server GraphQL path, fix O(n) rate-limit eviction (#902)
- Gate hot quote, chart, stream and dispatch paths (#901)
- Gate the server's service layer (#815)
- Bench the FMP and Polygon wire parsers (#819)
- Measure real dispatch, decode and wire parsing (#785)
- Pass time lists as slices, not per-row Vecs (#770)
- Fewer allocations in backtest frames (#766)
- Fewer allocations for typed time and batch quote frames (#761)
- Gate nested frames, House PDF and alerts (#728)
- Gate DataFrame conversions (#716)
- Iterate chaikin oscillator without indexing (#721)
- Bench dispatch and backtesting paths (#723)
- Iterate mfi, cmo and ema loops without indexing (#719)

### 📝 Documentation

- Match provider capability docs to the bridges (#1114)
- Absolute README links and a valid install snippet (#1075)
- Plain list separators and corrected tool text (#1071)
- Plain prose in rustdoc comments (#1068)
- Correct stale facts and examples across the guides (#1057)
- Sentence-case headings, drop dashes, refresh MCP tool list (#1036)
- Rewrite prose plainly and correct stale facts (#1026)
- Fix contributor docs drift after crate split (#920)
- Bind public paths only (#858)
- Point non_exhaustive construction at init! (#810)
- Bind response types on provider pages (#782)
- Document alert, depth, trade, options and economic streams (#781)
- Add design principles to CONTRIBUTING (#780)
- Fix first-use gaps and use instruction claims (#729)
- Nested, list, series and streaming DataFrames (#718)

### 📦 Dependencies

- Bump debian from `734a72b` to `e67eeea` in /server (#1000)
- Bump debian from `734a72b` to `e67eeea` in /mcp (#999)
- Bump serde past yanked 1.0.229 (#1004)
- Bump the all-dependencies group with 2 updates (#998)
- Bump serde_json to 1.0.157 (#1001)
- Bump filelock from 4.2.10 to 4.3.0 in /v1 in the uv group across 1 directory (#932)
- Bump the all-dependencies group across 1 directory with 9 updates (#912)
- Bump soothfast to 0.12.0 (#821)
- Bump soothfast to 0.11.0 (#809)
- Bump soothfast to 0.10.0 (#789)
- Bump soupsieve to 4.1.3 in v1 (#755)
- Soothfast 0.9.1, workflows to master (#748)
- Bump soothfast to 0.9.0 (#732)
- Bump cookie to 0.18.3 for RUSTSEC-2026-0594 (#704)
- Bump the all-dependencies group with 4 updates (#694)
- Bump rust from `ff52144` to `7c7d4eb` in /server (#688)
- Bump rust from `ff52144` to `7c7d4eb` in /finance-query-mcp (#687)
- Bump url to 2.5.9 for RUSTSEC-2026-0592 (#686)

### 🔧 Internal

- Ship LICENSE in each crate, cap release notes length (#1056)
- Add a readme to the types and backtesting crates (#1045)
- Narrow facade package contents and fix stale docs (#1037)
- Remove dead code and stale repo references (#1027)
- Yahoo wire request and row decoder for screeners (#1015)
- Typed screener fields, filters and categories (#1014)
- Run checks on stacked pull requests (#1008)
- Accept the 4.0 renames into probes.lock (#996)
- Trim provider residue from base (#992)
- Post-split hygiene, stale allows and unused deps (#987)
- Decouple the Yahoo crate from EDGAR (#983)
- Pre-tag CI wiring and doc text cleanup (#981)
- Rename base's adapter leftovers to a provider kit (#980)
- Extract the Yahoo adapter into its own crate (#978)
- Extract the FRED adapter into its own crate (#977)
- Move Tickers and indices to the facade (#974)
- Move PriceStream and EconomicStream to the facade (#973)
- Expose handle support items from base (#971)
- Move the Ticker handle to the facade (#972)
- Define finance result types in models (#965)
- Inject EDGAR and FRED through the registry (#970)
- Give ProviderSet a typed extension slot (#969)
- Split Yahoo wire types from stream updates (#966)
- Define ClientConfig in a neutral module (#964)
- Accept the renamed fields into probes.lock (#963)
- Flatten single-file module directories (#962)
- Declare MSRV 1.95, mark internal crates, alias provider features (#955)
- Accept the 52-week rename for the indices probe (#953)
- Drop orphan manifest comments and repeated COPYs (#952)
- bench: Run rayon on the measuring thread (#946)
- Bump soothfast to 0.15.1 (#941)
- Ignore paths no bench reads in the gate (#939)
- Run the bench gate on self-hosted runner pools (#935)
- Run live-network tests nightly only, add a CI timing report (#933)
- Accept the 52-week rename into probes.lock (#934)
- Parallelize clippy chain and feature checks, narrow fuzz (#921)
- Re-pin rust-toolchain to the current stable commit (#930)
- Prune stale caches after failed master runs too (#928)
- Bump soothfast to 0.14.3 (#927)
- Bump step-security/harden-runner from 2.21.1 to 2.23.0 (#896)
- Bump taiki-e/install-action from 2.86.7 to 2.90.8 (#895)
- Bump ossf/scorecard-action from 2.4.4 to 2.6.0 (#898)
- Bump actions/labeler from 6.1.0 to 7.0.0 (#897)
- Bump rust-lang/crates-io-auth-action from 1.0.4 to 1.0.6 (#894)
- Turn alloc snapshot claims into budgets (#913)
- Bump soothfast to 0.14.1, gate the server on its own changes (#911)
- Bump soothfast to 0.13.2 (#908)
- Move Docker layer cache from Actions to GHCR (#907)
- Publish every workspace crate in dependency order (#887)
- Bump soothfast to 0.13.1 (#890)
- Move library crates under crates/, MCP to mcp/ (#889)
- Rename finance-query-core to finance-query-base (#886)
- Bump soothfast to 0.12.1 (#884)
- Drop moved paths from the fuzz filter (#876)
- Finalize the facade (#875)
- Move World Bank, FiscalData, BLS, Frankfurter, CFTC into crates (#873)
- Cover workspace crates under crates/ (#865)
- Build cross-crate models with init! (#863)
- Pre-split visibility (#861)
- Move provider API functions into their adapters (#860)
- Pin tracing targets to finance_query::* (#855)
- Split streaming into core, Polygon and facade files (#859)
- Split the provider registry, ungate adapters/common (#857)
- Inherit workspace package and dependencies (#856)
- Drop the dead docs ignore entry (#828)
- Cover every calendar dispatch arm (#816)
- Give docs checks their own test package (#811)
- Fail when core code calls provider adapters (#805)
- Table-driven provider registry (#804)
- Offline tests for five more server services (#797)
- Lift the rate limit for the probe server (#796)
- Cut per-PR jobs and cross-PR reruns (#793)
- Accept backtest probe after fraction fields (#792)
- Parse Senate eFD rows offline (#786)
- Cover server service helpers and forex (#783)
- Capture a real secFilings fixture (#771)
- Read typed timestamps with the micros helper (#767)
- Cover remaining batch to_dataframe impls (#757)
- Pin translation bench backend state (#754)
- FieldsInit derive, widen model internals (#744)
- Key model docs on public paths (#734)
- Move DataFrame plumbing for models split (#736)
- Move request types out of models (#735)
- Trim per-PR jobs (#733)
- Cover Yahoo pricing decode and batch parse (#722)
- Split backtesting into its own crate (#711)
- Remove undeclared coingecko crypto module (#712)
- Derive the PerformanceMetrics frame (#707)
- Prepare the models crate split (#708)
- Bump github/codeql-action/upload-sarif from 4.39.1 to 4.39.3 (#692)
- Bump docker/login-action from 4.6.0 to 4.8.0 (#691)
- Bump dorny/paths-filter from 4.0.2 to 4.0.3 (#693)
- Bump docker/setup-buildx-action from 4.3.0 to 4.4.1 (#690)
- Bump docker/build-push-action from 7.2.0 to 7.4.0 (#689)
- Split shared types into a new crate (#699)
- Bump soothfast to 0.8.0 (#697)
- Prepare the types crate split (#682)
- Bump soothfast to 0.7.0 (#679)

---

### 🔍 API surface

```
ADDED    finance_query::AcquiredDisposed
ADDED    finance_query::AroonData::to_dataframe
ADDED    finance_query::BatchBacktestResponse
ADDED    finance_query::BatchCalendarResponse
ADDED    finance_query::BatchQuotesAs
ADDED    finance_query::BenchmarkPerformance
ADDED    finance_query::BenchmarkPerformance::to_dataframe
ADDED    finance_query::BollingerBandsData::to_dataframe
ADDED    finance_query::CalendarDetail::earnings
ADDED    finance_query::CalendarEvent::vec_to_dataframe
ADDED    finance_query::CalendarProvider
ADDED    finance_query::Candle::to_dataframe
ADDED    finance_query::Capability::name
ADDED    finance_query::CapitalGain::to_dataframe
ADDED    finance_query::Chamber
ADDED    finance_query::Chart::pivot_points
ADDED    finance_query::ChartMeta::to_dataframe
ADDED    finance_query::ChartProvider
ADDED    finance_query::CommoditiesProvider
ADDED    finance_query::Commodity::quote
ADDED    finance_query::CommodityQuote::to_dataframe
ADDED    finance_query::CompanyProfile::to_dataframe
ADDED    finance_query::CongressionalTrade::to_dataframe
ADDED    finance_query::CorporateProvider
ADDED    finance_query::CotObservation::to_dataframe
ADDED    finance_query::CryptoCoin::chart
ADDED    finance_query::CryptoCoin::quote
ADDED    finance_query::CryptoCoin::tvl
ADDED    finance_query::CryptoQuote::to_dataframe
ADDED    finance_query::Currency::to_dataframe
ADDED    finance_query::CustomIndicator
ADDED    finance_query::CustomScreenerResults
ADDED    finance_query::Discovery::delisted_stocks_page
ADDED    finance_query::Discovery::search
ADDED    finance_query::DiscoveryProvider
ADDED    finance_query::Dividend::to_dataframe
ADDED    finance_query::DividendAnalytics::to_dataframe
ADDED    finance_query::DonchianChannelsData::to_dataframe
ADDED    finance_query::EarningsSurprise::to_dataframe
ADDED    finance_query::EarningsTime
ADDED    finance_query::EarningsTranscript::to_dataframe
ADDED    finance_query::EarningsTranscript::to_nested_dataframe
ADDED    finance_query::EconomicCategory::to_dataframe
ADDED    finance_query::EconomicRelease::to_dataframe
ADDED    finance_query::EconomicSeriesMatch::to_dataframe
ADDED    finance_query::EdgarFiling::to_dataframe
ADDED    finance_query::EdgarFilingFile::to_dataframe
ADDED    finance_query::EdgarFilingIndexDirectory
ADDED    finance_query::EdgarFilingIndexDirectory::to_dataframe
ADDED    finance_query::EdgarFilingIndexDirectory::to_nested_dataframe
ADDED    finance_query::EdgarFilingIndexItem::to_dataframe
ADDED    finance_query::EdgarFilings::to_dataframe
ADDED    finance_query::EdgarFilings::to_nested_dataframe
ADDED    finance_query::EdgarSubmissions::to_dataframe
ADDED    finance_query::EdgarSubmissions::to_nested_dataframe
ADDED    finance_query::ElderRayData::to_dataframe
ADDED    finance_query::EmployeeCount::to_dataframe
ADDED    finance_query::EquityCategoryCondition
ADDED    finance_query::EquityExchange
ADDED    finance_query::EquityField::gt
ADDED    finance_query::EquityFilter
ADDED    finance_query::EquityIndustry
ADDED    finance_query::EquityPeerGroup
ADDED    finance_query::EquityRegion
ADDED    finance_query::EquityRegion::is
ADDED    finance_query::EquitySector
ADDED    finance_query::EtfCountryWeighting::to_dataframe
ADDED    finance_query::EtfHolding::to_dataframe
ADDED    finance_query::EtfProfile::to_dataframe
ADDED    finance_query::EtfProfile::to_nested_dataframe
ADDED    finance_query::EtfSectorWeighting::to_dataframe
ADDED    finance_query::Exchange::to_dataframe
ADDED    finance_query::ExchangeInfo::to_dataframe
ADDED    finance_query::ExecutiveCompensation::to_dataframe
ADDED    finance_query::FactUnit::to_dataframe
ADDED    finance_query::FactsByTaxonomy::to_dataframe
ADDED    finance_query::FailToDeliver::to_dataframe
ADDED    finance_query::FearAndGreed::to_dataframe
ADDED    finance_query::FilingSearchHit::to_dataframe
ADDED    finance_query::FilingSearchResults
ADDED    finance_query::FilingSection::to_dataframe
ADDED    finance_query::Filings::get
ADDED    finance_query::Filings::search_all
ADDED    finance_query::FilingsProvider
ADDED    finance_query::FinanceError::with_provider
ADDED    finance_query::FinanceError::with_service
ADDED    finance_query::FinanceError::with_symbol
ADDED    finance_query::FinancialRatiosTtm::to_dataframe
ADDED    finance_query::FinancialStatement::to_dataframe
ADDED    finance_query::FinancialStatement::to_wide_dataframe
ADDED    finance_query::FiscalQuarter
ADDED    finance_query::ForexQuote::to_dataframe
ADDED    finance_query::FrameEnum
ADDED    finance_query::FundCategory
ADDED    finance_query::FundCategoryCondition
ADDED    finance_query::FundExchange
ADDED    finance_query::FundFilter
ADDED    finance_query::FundamentalsProvider
ADDED    finance_query::FuturesProvider
ADDED    finance_query::FuturesQuote::to_dataframe
ADDED    finance_query::GlobalCryptoStats
ADDED    finance_query::GlobalCryptoStats::to_dataframe
ADDED    finance_query::GradingAction::to_dataframe
ADDED    finance_query::GroupedBars
ADDED    finance_query::GrowthCompany
ADDED    finance_query::GrowthCompany::to_dataframe
ADDED    finance_query::HolidayStatus
ADDED    finance_query::IchimokuData::to_dataframe
ADDED    finance_query::IndexConstituent::to_dataframe
ADDED    finance_query::IndexConstituentChange::to_dataframe
ADDED    finance_query::IndexQuote::to_dataframe
ADDED    finance_query::Indicator::keys
ADDED    finance_query::IndicatorError::custom
ADDED    finance_query::IndicatorInput
ADDED    finance_query::IndicatorInput::series
ADDED    finance_query::IndicatorOutput
ADDED    finance_query::IndicatorsSummary::to_dataframe
ADDED    finance_query::IndicesProvider
ADDED    finance_query::Industry::as_slug
ADDED    finance_query::IndustryCompany
ADDED    finance_query::IndustryCompany::to_dataframe
ADDED    finance_query::IndustryData::to_dataframe
ADDED    finance_query::IndustryData::to_nested_dataframe
ADDED    finance_query::IndustryOverview
ADDED    finance_query::IndustryOverview::to_dataframe
ADDED    finance_query::IndustryPe::to_dataframe
ADDED    finance_query::IndustryPerformance
ADDED    finance_query::IndustryPerformance::to_dataframe
ADDED    finance_query::IndustryResearchReport
ADDED    finance_query::IndustryResearchReport::to_dataframe
ADDED    finance_query::InitOptions
ADDED    finance_query::InsiderTrade::to_dataframe
ADDED    finance_query::InstitutionalHolding::to_dataframe
ADDED    finance_query::Interval::as_str
ADDED    finance_query::IpoDealStatus
ADDED    finance_query::KeltnerChannelsData::to_dataframe
ADDED    finance_query::KeyMetricsTtm::to_dataframe
ADDED    finance_query::ListingStatus
ADDED    finance_query::LookupQuote::to_dataframe
ADDED    finance_query::MacdData::to_dataframe
ADDED    finance_query::MacroObservation
ADDED    finance_query::MacroObservation::to_dataframe
ADDED    finance_query::Market::grouped_daily
ADDED    finance_query::MarketCalendarEntry::vec_to_dataframe
ADDED    finance_query::MarketProvider
ADDED    finance_query::MarketSnapshot::to_dataframe
ADDED    finance_query::MarketState
ADDED    finance_query::MarketSummaryQuote::to_dataframe
ADDED    finance_query::MarketTime::to_dataframe
ADDED    finance_query::MoverQuote::to_dataframe
ADDED    finance_query::News::to_dataframe
ADDED    finance_query::NewsThumbnail
ADDED    finance_query::NewsThumbnail::to_dataframe
ADDED    finance_query::NewsThumbnail::to_nested_dataframe
ADDED    finance_query::Operation::capability
ADDED    finance_query::OptionChain::to_dataframe
ADDED    finance_query::OptionChain::to_nested_dataframe
ADDED    finance_query::OptionContract::to_dataframe
ADDED    finance_query::OptionType
ADDED    finance_query::Options::calls
ADDED    finance_query::Options::expiration_dates
ADDED    finance_query::Options::from_contracts
ADDED    finance_query::Options::puts
ADDED    finance_query::OptionsProvider
ADDED    finance_query::PageCursor::continuation
ADDED    finance_query::PageMetadata
ADDED    finance_query::ParseEnumError
ADDED    finance_query::PerformingCompany
ADDED    finance_query::PerformingCompany::to_dataframe
ADDED    finance_query::PressRelease::to_dataframe
ADDED    finance_query::PriceTargetConsensus::to_dataframe
ADDED    finance_query::PriceTargetSummary::to_dataframe
ADDED    finance_query::ProtocolTvl
ADDED    finance_query::ProtocolTvl::to_dataframe
ADDED    finance_query::ProtocolTvl::to_nested_dataframe
ADDED    finance_query::Provider::capabilities
ADDED    finance_query::Provider::custom
ADDED    finance_query::Provider::from_id_str
ADDED    finance_query::Provider::is_built_in_id
ADDED    finance_query::ProviderAdapter
ADDED    finance_query::ProviderCore
ADDED    finance_query::ProviderFiling::to_dataframe
ADDED    finance_query::ProviderOptions
ADDED    finance_query::ProviderOptions::current
ADDED    finance_query::Quote::as_raw
ADDED    finance_query::Quote::into_pretty
ADDED    finance_query::Quote::into_raw
ADDED    finance_query::Quote::to_dataframe
ADDED    finance_query::QuoteProvider
ADDED    finance_query::QuoteSummaryResponse::to_dataframe
ADDED    finance_query::QuoteSummaryResponse::to_nested_dataframe
ADDED    finance_query::RatingConsensus::to_dataframe
ADDED    finance_query::RecommendationKey
ADDED    finance_query::ReleaseDate
ADDED    finance_query::ResearchReport::to_dataframe
ADDED    finance_query::RetryPolicy::base_delay
ADDED    finance_query::RetryPolicy::jitter
ADDED    finance_query::RetryPolicy::max_delay
ADDED    finance_query::RetryPolicy::max_retry_after
ADDED    finance_query::RetryPolicy::multiplier
ADDED    finance_query::RiskFactor::to_dataframe
ADDED    finance_query::ScreenCriteria
ADDED    finance_query::ScreenCriteria::new
ADDED    finance_query::ScreenMatch
ADDED    finance_query::ScreenMatch::to_dataframe
ADDED    finance_query::ScreenResults
ADDED    finance_query::ScreenerCategory
ADDED    finance_query::ScreenerCategoryField
ADDED    finance_query::ScreenerComparison
ADDED    finance_query::ScreenerFieldInfo
ADDED    finance_query::ScreenerFieldInfo::all
ADDED    finance_query::ScreenerFieldKind
ADDED    finance_query::ScreenerFilter
ADDED    finance_query::ScreenerFilter::all
ADDED    finance_query::ScreenerFilter::and
ADDED    finance_query::ScreenerFilter::any
ADDED    finance_query::ScreenerFilter::or
ADDED    finance_query::ScreenerOperator
ADDED    finance_query::ScreenerOptions
ADDED    finance_query::ScreenerQuery::page_after
ADDED    finance_query::ScreenerQuote::to_dataframe
ADDED    finance_query::ScreenerQuoteType
ADDED    finance_query::ScreenerQuoteType::as_str
ADDED    finance_query::ScreenerRow
ADDED    finance_query::ScreenerRow::category
ADDED    finance_query::ScreenerRow::category_str
ADDED    finance_query::ScreenerUnit
ADDED    finance_query::ScreenerValue
ADDED    finance_query::SearchNews::to_dataframe
ADDED    finance_query::SearchNews::to_nested_dataframe
ADDED    finance_query::SearchQuote::to_dataframe
ADDED    finance_query::SearchResults::to_dataframe
ADDED    finance_query::SearchResults::to_nested_dataframe
ADDED    finance_query::SectorCompany
ADDED    finance_query::SectorCompany::to_dataframe
ADDED    finance_query::SectorData::to_dataframe
ADDED    finance_query::SectorData::to_nested_dataframe
ADDED    finance_query::SectorEtf
ADDED    finance_query::SectorEtf::to_dataframe
ADDED    finance_query::SectorIndustry
ADDED    finance_query::SectorIndustry::to_dataframe
ADDED    finance_query::SectorMutualFund
ADDED    finance_query::SectorMutualFund::to_dataframe
ADDED    finance_query::SectorOverview
ADDED    finance_query::SectorOverview::to_dataframe
ADDED    finance_query::SectorPe::to_dataframe
ADDED    finance_query::SectorPerformance::to_dataframe
ADDED    finance_query::SectorPerformanceHistory::to_dataframe
ADDED    finance_query::SectorPerformanceHistory::to_nested_dataframe
ADDED    finance_query::SectorResearchReport
ADDED    finance_query::SectorResearchReport::to_dataframe
ADDED    finance_query::SectorReturns
ADDED    finance_query::SectorReturns::to_dataframe
ADDED    finance_query::Sentiment::neutral
ADDED    finance_query::Sentiment::to_dataframe
ADDED    finance_query::SeriesFrequency
ADDED    finance_query::ShareFloat::to_dataframe
ADDED    finance_query::ShareType
ADDED    finance_query::ShortInterest::to_dataframe
ADDED    finance_query::ShortVolume::to_dataframe
ADDED    finance_query::SimilarSymbol::to_dataframe
ADDED    finance_query::SortOrder
ADDED    finance_query::SortOrder::as_str
ADDED    finance_query::Spark::to_dataframe
ADDED    finance_query::Split::to_dataframe
ADDED    finance_query::StochasticData::to_dataframe
ADDED    finance_query::StockBar::to_dataframe
ADDED    finance_query::StockBarsRequest::with_sort
ADDED    finance_query::StockListing::to_dataframe
ADDED    finance_query::StockType::to_dataframe
ADDED    finance_query::StreamErrorKind
ADDED    finance_query::SupertrendData
ADDED    finance_query::SupertrendData::to_dataframe
ADDED    finance_query::SymbolDetails::to_dataframe
ADDED    finance_query::SymbolError
ADDED    finance_query::SymbolMap
ADDED    finance_query::SymbolMatch::to_dataframe
ADDED    finance_query::SymbolSentiment::to_dataframe
ADDED    finance_query::ThumbnailResolution
ADDED    finance_query::ThumbnailResolution::to_dataframe
ADDED    finance_query::TickerChange::to_dataframe
ADDED    finance_query::TimeRange::as_str
ADDED    finance_query::ToDataFrame
ADDED    finance_query::TradeType
ADDED    finance_query::TransactionCode
ADDED    finance_query::TranscriptParagraph
ADDED    finance_query::TranscriptParagraph::to_dataframe
ADDED    finance_query::TreasuryAuction::to_dataframe
ADDED    finance_query::TreasuryAuctionQuery::new
ADDED    finance_query::TreasurySecurityType
ADDED    finance_query::TrendingCoin
ADDED    finance_query::TrendingCoin::to_dataframe
ADDED    finance_query::TrendingQuote::to_dataframe
ADDED    finance_query::TvlPoint
ADDED    finance_query::TvlPoint::to_dataframe
ADDED    finance_query::UpcomingAuction::to_dataframe
ADDED    finance_query::alphavantage::EarningsCalendarEntry
ADDED    finance_query::alphavantage::EarningsCalendarEntry::to_dataframe
ADDED    finance_query::alphavantage::EarningsHorizon
ADDED    finance_query::alphavantage::InitOptions
ADDED    finance_query::alphavantage::IpoCalendarEntry
ADDED    finance_query::alphavantage::IpoCalendarEntry::to_dataframe
ADDED    finance_query::alphavantage::earnings_calendar
ADDED    finance_query::alphavantage::init_with
ADDED    finance_query::alphavantage::ipo_calendar
ADDED    finance_query::backtesting::CommissionFn
ADDED    finance_query::backtesting::CustomIndicator
ADDED    finance_query::backtesting::CustomSeries
ADDED    finance_query::backtesting::IndicatorInput
ADDED    finance_query::backtesting::IndicatorInput::series
ADDED    finance_query::backtesting::IndicatorOutput
ADDED    finance_query::backtesting::IndicatorSeries
ADDED    finance_query::backtesting::SpecLimits
ADDED    finance_query::backtesting::StrategySpec
ADDED    finance_query::backtesting::SupertrendFollow
ADDED    finance_query::backtesting::comparison::ComparisonRow::to_dataframe
ADDED    finance_query::backtesting::config::builder::BacktestConfigBuilder::commission_fn
ADDED    finance_query::backtesting::engine::BacktestEngine::run
ADDED    finance_query::backtesting::indicator::CustomSeries
ADDED    finance_query::backtesting::indicator::CustomSeries::key
ADDED    finance_query::backtesting::indicator::CustomSeries::new
ADDED    finance_query::backtesting::optimizer::OptimizationReport::to_dataframe
ADDED    finance_query::backtesting::optimizer::ParamValue::as_float
ADDED    finance_query::backtesting::optimizer::pareto::ParetoReport::to_dataframe
ADDED    finance_query::backtesting::portfolio::AllocationMode
ADDED    finance_query::backtesting::portfolio::config::AllocationMode
ADDED    finance_query::backtesting::refs::Abs
ADDED    finance_query::backtesting::refs::AliasedRef
ADDED    finance_query::backtesting::refs::Arith
ADDED    finance_query::backtesting::refs::BollingerBandsConfig
ADDED    finance_query::backtesting::refs::Constant
ADDED    finance_query::backtesting::refs::CustomRef
ADDED    finance_query::backtesting::refs::Derived
ADDED    finance_query::backtesting::refs::DonchianChannelsConfig
ADDED    finance_query::backtesting::refs::ElderRayConfig
ADDED    finance_query::backtesting::refs::GapRate
ADDED    finance_query::backtesting::refs::IntoRef
ADDED    finance_query::backtesting::refs::KeltnerChannelsConfig
ADDED    finance_query::backtesting::refs::PriceChangeRate
ADDED    finance_query::backtesting::refs::StochasticRsiKRef
ADDED    finance_query::backtesting::refs::SupertrendIsUptrendRef
ADDED    finance_query::backtesting::refs::aliased
ADDED    finance_query::backtesting::refs::bollinger_bands
ADDED    finance_query::backtesting::refs::combinators::Abs
ADDED    finance_query::backtesting::refs::combinators::Arith
ADDED    finance_query::backtesting::refs::combinators::Constant
ADDED    finance_query::backtesting::refs::combinators::Derived
ADDED    finance_query::backtesting::refs::combinators::IntoRef
ADDED    finance_query::backtesting::refs::combinators::constant
ADDED    finance_query::backtesting::refs::constant
ADDED    finance_query::backtesting::refs::custom
ADDED    finance_query::backtesting::refs::custom::AliasedRef
ADDED    finance_query::backtesting::refs::custom::CustomRef
ADDED    finance_query::backtesting::refs::custom::aliased
ADDED    finance_query::backtesting::refs::custom::custom
ADDED    finance_query::backtesting::refs::custom::indicator
ADDED    finance_query::backtesting::refs::donchian_channels
ADDED    finance_query::backtesting::refs::elder_ray
ADDED    finance_query::backtesting::refs::gap_rate
ADDED    finance_query::backtesting::refs::indicator
ADDED    finance_query::backtesting::refs::keltner_channels
ADDED    finance_query::backtesting::refs::mcginley_dynamic
ADDED    finance_query::backtesting::refs::moving_averages::mcginley_dynamic
ADDED    finance_query::backtesting::refs::oscillators::StochasticRsiKRef
ADDED    finance_query::backtesting::refs::power::ElderRayConfig
ADDED    finance_query::backtesting::refs::power::elder_ray
ADDED    finance_query::backtesting::refs::price::GapRate
ADDED    finance_query::backtesting::refs::price::PriceChangeRate
ADDED    finance_query::backtesting::refs::price::gap_rate
ADDED    finance_query::backtesting::refs::price::price_change_rate
ADDED    finance_query::backtesting::refs::price_change_rate
ADDED    finance_query::backtesting::refs::trend::SupertrendIsUptrendRef
ADDED    finance_query::backtesting::refs::volatility::BollingerBandsConfig
ADDED    finance_query::backtesting::refs::volatility::DonchianChannelsConfig
ADDED    finance_query::backtesting::refs::volatility::KeltnerChannelsConfig
ADDED    finance_query::backtesting::refs::volatility::bollinger_bands
ADDED    finance_query::backtesting::refs::volatility::donchian_channels
ADDED    finance_query::backtesting::refs::volatility::keltner_channels
ADDED    finance_query::backtesting::result::EquityPoint::to_dataframe
ADDED    finance_query::backtesting::result::metrics::PerformanceMetrics::to_dataframe
ADDED    finance_query::backtesting::spec::SpecLimits
ADDED    finance_query::backtesting::spec::StrategySpec
ADDED    finance_query::backtesting::spec::StrategySpec::from_value_with
ADDED    finance_query::backtesting::strategy::IndicatorSeries
ADDED    finance_query::backtesting::strategy::SupertrendFollow
ADDED    finance_query::backtesting::strategy::prebuilt::SupertrendFollow
ADDED    finance_query::client_handle::ClientHandle
ADDED    finance_query::coingecko
ADDED    finance_query::coingecko::CoinQuote
ADDED    finance_query::coingecko::CoinQuote::to_dataframe
ADDED    finance_query::coingecko::coin
ADDED    finance_query::coingecko::coins
ADDED    finance_query::coingecko::global
ADDED    finance_query::coingecko::search
ADDED    finance_query::coingecko::trending
ADDED    finance_query::defillama
ADDED    finance_query::defillama::ChainAllocation
ADDED    finance_query::defillama::ChainAllocation::to_dataframe
ADDED    finance_query::defillama::ChainTvl
ADDED    finance_query::defillama::ChainTvl::to_dataframe
ADDED    finance_query::defillama::StablecoinSupply
ADDED    finance_query::defillama::StablecoinSupply::to_dataframe
ADDED    finance_query::defillama::chains
ADDED    finance_query::defillama::stablecoins
ADDED    finance_query::domains::crypto::CryptoCoin::chart
ADDED    finance_query::edgar::EdgarOptions
ADDED    finance_query::edgar::filing_index_under
ADDED    finance_query::edgar::init_with
ADDED    finance_query::error::FinanceError::with_provider
ADDED    finance_query::error::FinanceError::with_service
ADDED    finance_query::error::FinanceError::with_symbol
ADDED    finance_query::error::StreamErrorKind
ADDED    finance_query::feeds::FeedEntry::to_dataframe
ADDED    finance_query::feeds::parser::find
ADDED    finance_query::feeds::parser::find_byte
ADDED    finance_query::feeds::parser::trim_ascii
ADDED    finance_query::feeds::parser::unescape
ADDED    finance_query::finance::CustomScreenerField
ADDED    finance_query::finance::sealed::Sealed
ADDED    finance_query::finance::yahoo_transcript
ADDED    finance_query::finance::yahoo_transcripts
ADDED    finance_query::fmp::AnalystEstimate
ADDED    finance_query::fmp::AnalystEstimate::to_dataframe
ADDED    finance_query::fmp::AnalystRecommendation
ADDED    finance_query::fmp::AnalystRecommendation::to_dataframe
ADDED    finance_query::fmp::InitOptions
ADDED    finance_query::fmp::analyst_estimates
ADDED    finance_query::fmp::analyst_recommendations
ADDED    finance_query::fmp::init_with
ADDED    finance_query::format::Format
ADDED    finance_query::fred::InitOptions
ADDED    finance_query::fred::TreasuryYield::to_dataframe
ADDED    finance_query::fred::init_with
ADDED    finance_query::fundamental_types
ADDED    finance_query::fundamental_types::ACCOUNTS_PAYABLE
ADDED    finance_query::fundamental_types::ACCOUNTS_RECEIVABLE
ADDED    finance_query::fundamental_types::ACCUMULATED_DEPRECIATION
ADDED    finance_query::fundamental_types::ADDITIONAL_PAID_IN_CAPITAL
ADDED    finance_query::fundamental_types::BASIC_AVERAGE_SHARES
ADDED    finance_query::fundamental_types::BASIC_EPS
ADDED    finance_query::fundamental_types::BEGINNING_CASH_POSITION
ADDED    finance_query::fundamental_types::CAPITAL_EXPENDITURE
ADDED    finance_query::fundamental_types::CAPITAL_EXPENDITURE_REPORTED
ADDED    finance_query::fundamental_types::CASH_AND_CASH_EQUIVALENTS
ADDED    finance_query::fundamental_types::CASH_CASH_EQUIVALENTS_AND_SHORT_TERM_INVESTMENTS
ADDED    finance_query::fundamental_types::CASH_DIVIDENDS_PAID
ADDED    finance_query::fundamental_types::CASH_FINANCIAL
ADDED    finance_query::fundamental_types::CASH_FLOW_FROM_CONTINUING_FINANCING_ACTIVITIES
ADDED    finance_query::fundamental_types::CASH_FLOW_FROM_CONTINUING_INVESTING_ACTIVITIES
ADDED    finance_query::fundamental_types::CASH_FLOW_FROM_CONTINUING_OPERATING_ACTIVITIES
ADDED    finance_query::fundamental_types::CHANGESIN_CASH
ADDED    finance_query::fundamental_types::CHANGES_IN_ACCOUNT_RECEIVABLES
ADDED    finance_query::fundamental_types::CHANGE_IN_ACCOUNT_PAYABLE
ADDED    finance_query::fundamental_types::CHANGE_IN_INVENTORY
ADDED    finance_query::fundamental_types::CHANGE_IN_OTHER_WORKING_CAPITAL
ADDED    finance_query::fundamental_types::CHANGE_IN_RECEIVABLES
ADDED    finance_query::fundamental_types::CHANGE_IN_WORKING_CAPITAL
ADDED    finance_query::fundamental_types::COMMON_STOCK
ADDED    finance_query::fundamental_types::COMMON_STOCK_DIVIDEND_PAID
ADDED    finance_query::fundamental_types::COMMON_STOCK_EQUITY
ADDED    finance_query::fundamental_types::COMMON_STOCK_ISSUANCE
ADDED    finance_query::fundamental_types::COMMON_STOCK_PAYMENTS
ADDED    finance_query::fundamental_types::COST_OF_REVENUE
ADDED    finance_query::fundamental_types::CURRENT_ASSETS
ADDED    finance_query::fundamental_types::CURRENT_DEBT
ADDED    finance_query::fundamental_types::CURRENT_DEFERRED_REVENUE
ADDED    finance_query::fundamental_types::CURRENT_LIABILITIES
ADDED    finance_query::fundamental_types::DEFERRED_INCOME_TAX
ADDED    finance_query::fundamental_types::DEPRECIATION_AND_AMORTIZATION
ADDED    finance_query::fundamental_types::DILUTED_AVERAGE_SHARES
ADDED    finance_query::fundamental_types::DILUTED_EPS
ADDED    finance_query::fundamental_types::EBIT
ADDED    finance_query::fundamental_types::EBITDA
ADDED    finance_query::fundamental_types::EFFECT_OF_EXCHANGE_RATE_CHANGES
ADDED    finance_query::fundamental_types::END_CASH_POSITION
ADDED    finance_query::fundamental_types::FINANCING_CASH_FLOW
ADDED    finance_query::fundamental_types::FREE_CASH_FLOW
ADDED    finance_query::fundamental_types::GOODWILL
ADDED    finance_query::fundamental_types::GOODWILL_AND_OTHER_INTANGIBLE_ASSETS
ADDED    finance_query::fundamental_types::GROSS_PPE
ADDED    finance_query::fundamental_types::GROSS_PROFIT
ADDED    finance_query::fundamental_types::INTEREST_EXPENSE
ADDED    finance_query::fundamental_types::INTEREST_INCOME
ADDED    finance_query::fundamental_types::INVENTORY
ADDED    finance_query::fundamental_types::INVESTED_CAPITAL
ADDED    finance_query::fundamental_types::INVESTING_CASH_FLOW
ADDED    finance_query::fundamental_types::INVESTMENTS_AND_ADVANCES
ADDED    finance_query::fundamental_types::LONG_TERM_DEBT
ADDED    finance_query::fundamental_types::LONG_TERM_DEBT_AND_CAPITAL_LEASE_OBLIGATION
ADDED    finance_query::fundamental_types::LONG_TERM_DEBT_ISSUANCE
ADDED    finance_query::fundamental_types::LONG_TERM_DEBT_PAYMENTS
ADDED    finance_query::fundamental_types::LONG_TERM_EQUITY_INVESTMENT
ADDED    finance_query::fundamental_types::NET_BUSINESS_PURCHASE_AND_SALE
ADDED    finance_query::fundamental_types::NET_COMMON_STOCK_ISSUANCE
ADDED    finance_query::fundamental_types::NET_DEBT
ADDED    finance_query::fundamental_types::NET_INCOME
ADDED    finance_query::fundamental_types::NET_INCOME_COMMON_STOCKHOLDERS
ADDED    finance_query::fundamental_types::NET_INCOME_FROM_CONTINUING_OPERATIONS
ADDED    finance_query::fundamental_types::NET_INCOME_FROM_CONTINUING_OPERATION_NET_MINORITY_INTEREST
ADDED    finance_query::fundamental_types::NET_INTEREST_INCOME
ADDED    finance_query::fundamental_types::NET_INVESTMENT_PURCHASE_AND_SALE
ADDED    finance_query::fundamental_types::NET_ISSUANCE_PAYMENTS_OF_DEBT
ADDED    finance_query::fundamental_types::NET_LONG_TERM_DEBT_ISSUANCE
ADDED    finance_query::fundamental_types::NET_NON_OPERATING_INTEREST_INCOME_EXPENSE
ADDED    finance_query::fundamental_types::NET_OTHER_FINANCING_CHARGES
ADDED    finance_query::fundamental_types::NET_OTHER_INVESTING_CHANGES
ADDED    finance_query::fundamental_types::NET_PPE
ADDED    finance_query::fundamental_types::NET_PPE_PURCHASE_AND_SALE
ADDED    finance_query::fundamental_types::NET_SHORT_TERM_DEBT_ISSUANCE
ADDED    finance_query::fundamental_types::NON_CURRENT_DEFERRED_REVENUE
ADDED    finance_query::fundamental_types::NON_CURRENT_DEFERRED_TAXES_LIABILITIES
ADDED    finance_query::fundamental_types::NORMALIZED_EBITDA
ADDED    finance_query::fundamental_types::OPERATING_CASH_FLOW
ADDED    finance_query::fundamental_types::OPERATING_EXPENSE
ADDED    finance_query::fundamental_types::OPERATING_INCOME
ADDED    finance_query::fundamental_types::OPERATING_REVENUE
ADDED    finance_query::fundamental_types::ORDINARY_SHARES_NUMBER
ADDED    finance_query::fundamental_types::OTHER_CURRENT_ASSETS
ADDED    finance_query::fundamental_types::OTHER_CURRENT_LIABILITIES
ADDED    finance_query::fundamental_types::OTHER_INCOME_EXPENSE
ADDED    finance_query::fundamental_types::OTHER_INTANGIBLE_ASSETS
ADDED    finance_query::fundamental_types::OTHER_NON_CASH_ITEMS
ADDED    finance_query::fundamental_types::OTHER_NON_CURRENT_ASSETS
ADDED    finance_query::fundamental_types::OTHER_NON_CURRENT_LIABILITIES
ADDED    finance_query::fundamental_types::PAYABLES_AND_ACCRUED_EXPENSES
ADDED    finance_query::fundamental_types::PREPAID_ASSETS
ADDED    finance_query::fundamental_types::PRETAX_INCOME
ADDED    finance_query::fundamental_types::PURCHASE_OF_BUSINESS
ADDED    finance_query::fundamental_types::PURCHASE_OF_INVESTMENT
ADDED    finance_query::fundamental_types::PURCHASE_OF_PPE
ADDED    finance_query::fundamental_types::RECEIVABLES
ADDED    finance_query::fundamental_types::RECONCILED_COST_OF_REVENUE
ADDED    finance_query::fundamental_types::RECONCILED_DEPRECIATION
ADDED    finance_query::fundamental_types::REPURCHASE_OF_CAPITAL_STOCK
ADDED    finance_query::fundamental_types::RESEARCH_AND_DEVELOPMENT
ADDED    finance_query::fundamental_types::RETAINED_EARNINGS
ADDED    finance_query::fundamental_types::SALE_OF_BUSINESS
ADDED    finance_query::fundamental_types::SALE_OF_INVESTMENT
ADDED    finance_query::fundamental_types::SALE_OF_PPE
ADDED    finance_query::fundamental_types::SELLING_GENERAL_AND_ADMIN
ADDED    finance_query::fundamental_types::SHARE_ISSUED
ADDED    finance_query::fundamental_types::STOCKHOLDERS_EQUITY
ADDED    finance_query::fundamental_types::STOCK_BASED_COMPENSATION
ADDED    finance_query::fundamental_types::TANGIBLE_BOOK_VALUE
ADDED    finance_query::fundamental_types::TAX_PROVISION
ADDED    finance_query::fundamental_types::TOTAL_ASSETS
ADDED    finance_query::fundamental_types::TOTAL_DEBT
ADDED    finance_query::fundamental_types::TOTAL_EQUITY_GROSS_MINORITY_INTEREST
ADDED    finance_query::fundamental_types::TOTAL_EXPENSES
ADDED    finance_query::fundamental_types::TOTAL_LIABILITIES_NET_MINORITY_INTEREST
ADDED    finance_query::fundamental_types::TOTAL_NON_CURRENT_ASSETS
ADDED    finance_query::fundamental_types::TOTAL_NON_CURRENT_LIABILITIES_NET_MINORITY_INTEREST
ADDED    finance_query::fundamental_types::TOTAL_OPERATING_INCOME_AS_REPORTED
ADDED    finance_query::fundamental_types::TOTAL_REVENUE
ADDED    finance_query::fundamental_types::TREASURY_STOCK
ADDED    finance_query::fundamental_types::WORKING_CAPITAL
ADDED    finance_query::indicators::BollingerBandsResult
ADDED    finance_query::indicators::CustomIndicator
ADDED    finance_query::indicators::Indicator::keys
ADDED    finance_query::indicators::IndicatorError::custom
ADDED    finance_query::indicators::IndicatorInput
ADDED    finance_query::indicators::IndicatorOutput
ADDED    finance_query::indicators::SupertrendData
ADDED    finance_query::indicators::SupertrendResult
ADDED    finance_query::indicators::bollinger::BollingerBandsResult
ADDED    finance_query::indicators::custom::CustomIndicator
ADDED    finance_query::indicators::custom::IndicatorInput
ADDED    finance_query::indicators::custom::IndicatorInput::series
ADDED    finance_query::indicators::custom::IndicatorOutput
ADDED    finance_query::indicators::elder_ray::ElderRayResult
ADDED    finance_query::indicators::fibonacci_retracement::FibonacciLevels::to_dataframe
ADDED    finance_query::indicators::pivot_points::PivotPoints::to_dataframe
ADDED    finance_query::indicators::summary::AroonData::to_dataframe
ADDED    finance_query::indicators::summary::BollingerBandsData::to_dataframe
ADDED    finance_query::indicators::summary::DonchianChannelsData::to_dataframe
ADDED    finance_query::indicators::summary::ElderRayData::to_dataframe
ADDED    finance_query::indicators::summary::IchimokuData::to_dataframe
ADDED    finance_query::indicators::summary::IndicatorsSummary::to_dataframe
ADDED    finance_query::indicators::summary::KeltnerChannelsData::to_dataframe
ADDED    finance_query::indicators::summary::MacdData::to_dataframe
ADDED    finance_query::indicators::summary::StochasticData::to_dataframe
ADDED    finance_query::indicators::summary::SupertrendData
ADDED    finance_query::indicators::summary::SupertrendData::to_dataframe
ADDED    finance_query::indicators::supertrend::SupertrendResult
ADDED    finance_query::indicators::zigzag::ZigZagPoint::to_dataframe
ADDED    finance_query::init
ADDED    finance_query::massive
ADDED    finance_query::massive::InitOptions
ADDED    finance_query::massive::init
ADDED    finance_query::massive::init_with
ADDED    finance_query::openfigi::SecurityMapping::to_dataframe
ADDED    finance_query::prelude
ADDED    finance_query::prelude::ToDataFrame
ADDED    finance_query::quote::AnnualReturn
ADDED    finance_query::quote::AnnualTotalReturns
ADDED    finance_query::quote::BalanceSheetHistory
ADDED    finance_query::quote::BalanceSheetHistoryQuarterly
ADDED    finance_query::quote::Benchmark
ADDED    finance_query::quote::BondHoldings
ADDED    finance_query::quote::BondRating
ADDED    finance_query::quote::CashflowStatementHistory
ADDED    finance_query::quote::CashflowStatementHistoryQuarterly
ADDED    finance_query::quote::EarningsCalendar
ADDED    finance_query::quote::EarningsChart
ADDED    finance_query::quote::EarningsEstimate
ADDED    finance_query::quote::EarningsHistoryEntry
ADDED    finance_query::quote::EarningsTrendPeriod
ADDED    finance_query::quote::EpsRevisions
ADDED    finance_query::quote::EpsTrend
ADDED    finance_query::quote::EquityHoldings
ADDED    finance_query::quote::FeesExpenses
ADDED    finance_query::quote::FeesExpensesCat
ADDED    finance_query::quote::FinancialsChart
ADDED    finance_query::quote::FundOwner
ADDED    finance_query::quote::GradeChange
ADDED    finance_query::quote::Holding
ADDED    finance_query::quote::IncomeStatementHistory
ADDED    finance_query::quote::IncomeStatementHistoryQuarterly
ADDED    finance_query::quote::InsiderHolder
ADDED    finance_query::quote::InsiderTransaction
ADDED    finance_query::quote::InstitutionOwner
ADDED    finance_query::quote::ManagementInfo
ADDED    finance_query::quote::PastQuarterlyReturns
ADDED    finance_query::quote::PerformanceOverviewCat
ADDED    finance_query::quote::QuarterlyEarnings
ADDED    finance_query::quote::QuarterlyFinancials
ADDED    finance_query::quote::RecommendationPeriod
ADDED    finance_query::quote::RevenueEstimate
ADDED    finance_query::quote::RiskOverviewStatistics
ADDED    finance_query::quote::RiskOverviewStatisticsCat
ADDED    finance_query::quote::RiskStatistic
ADDED    finance_query::quote::SecExhibit
ADDED    finance_query::quote::SecFiling
ADDED    finance_query::quote::SectorWeighting
ADDED    finance_query::quote::TrailingReturns
ADDED    finance_query::quote::TrailingReturnsCat
ADDED    finance_query::quote::TrailingReturnsNav
ADDED    finance_query::quote::TrendEstimate
ADDED    finance_query::quote::YearlyFinancials
ADDED    finance_query::quote::equity_performance
ADDED    finance_query::quote::equity_performance::PerformanceOverview
ADDED    finance_query::quote::fund_performance
ADDED    finance_query::quote::fund_performance::PerformanceOverview
ADDED    finance_query::risk::DrawdownResult
ADDED    finance_query::risk::DrawdownSpan
ADDED    finance_query::risk::RiskSummary::from_candles
ADDED    finance_query::risk::RiskSummary::to_dataframe
ADDED    finance_query::risk::WinLossStats
ADDED    finance_query::risk::align::from_candles_with_offsets
ADDED    finance_query::risk::drawdown::DrawdownSpan
ADDED    finance_query::risk::drawdown::max_drawdown_span
ADDED    finance_query::risk::max_drawdown_span
ADDED    finance_query::risk::ratios::WinLossStats
ADDED    finance_query::risk::returns
ADDED    finance_query::streaming::DepthStreamBuilder::max_reconnect_attempts
ADDED    finance_query::streaming::OptionsChainStreamBuilder::max_reconnect_attempts
ADDED    finance_query::streaming::TradeStreamBuilder::build
ADDED    finance_query::streaming::TradeStreamBuilder::max_reconnect_attempts
ADDED    finance_query::streaming::alerts::AlertEvent::to_dataframe
ADDED    finance_query::streaming::book::BookLevel::to_dataframe
ADDED    finance_query::streaming::book::OrderBookUpdate::to_dataframe
ADDED    finance_query::streaming::book::OrderBookUpdate::to_nested_dataframe
ADDED    finance_query::streaming::economic::SeriesUpdate::to_dataframe
ADDED    finance_query::streaming::options::Greeks::to_dataframe
ADDED    finance_query::streaming::options::OptionContractUpdate::to_dataframe
ADDED    finance_query::streaming::price_source::PriceSource
ADDED    finance_query::streaming::price_source::PriceStreamBuilder
ADDED    finance_query::streaming::price_source::PriceStreamBuilder::max_reconnect_attempts
ADDED    finance_query::streaming::price_source::PriceStreamBuilder::source
ADDED    finance_query::streaming::trades::TradeTick::to_dataframe
ADDED    finance_query::streaming::update::MarketHoursType
ADDED    finance_query::streaming::update::OptionType
ADDED    finance_query::streaming::update::PriceUpdate
ADDED    finance_query::streaming::update::PriceUpdate::to_dataframe
ADDED    finance_query::ticker::core::Ticker::backtest
ADDED    finance_query::ticker::core::Ticker::chart_range
ADDED    finance_query::ticker::core::Ticker::earnings_transcript
ADDED    finance_query::ticker::core::Ticker::nearest_expiration
ADDED    finance_query::ticker::core::Ticker::new
ADDED    finance_query::ticker::core::Ticker::options
ADDED    finance_query::ticker::core::Ticker::recommendation_trend
ADDED    finance_query::ticker::core::TickerBuilder::client
ADDED    finance_query::ticker::core::TickerBuilder::lang
ADDED    finance_query::ticker::core::TickerBuilder::proxy
ADDED    finance_query::ticker::core::TickerBuilder::region
ADDED    finance_query::ticker::core::TickerBuilder::region_code
ADDED    finance_query::ticker::core::TickerBuilder::timeout
ADDED    finance_query::tickers::core::Tickers::backtest
ADDED    finance_query::tickers::core::Tickers::new
ADDED    finance_query::tickers::core::Tickers::quotes
ADDED    finance_query::tickers::core::Tickers::quotes_as
ADDED    finance_query::tickers::core::TickersBuilder::build
ADDED    finance_query::tickers::core::TickersBuilder::client
ADDED    finance_query::tickers::core::TickersBuilder::lang
ADDED    finance_query::tickers::core::TickersBuilder::proxy
ADDED    finance_query::tickers::core::TickersBuilder::region
ADDED    finance_query::tickers::core::TickersBuilder::region_code
ADDED    finance_query::tickers::core::TickersBuilder::timeout
ADDED    finance_query::tickers::core::analysis::BatchBacktestResponse
ADDED    finance_query::tickers::core::corporate::BatchCalendarResponse
ADDED    finance_query::tickers::core::quotes::BatchQuotesAs
ADDED    finance_query::tickers::core::quotes::BatchQuotesResponse
ADDED    finance_query::tickers::symbol_error::SymbolError
ADDED    finance_query::tickers::symbol_map::SymbolMap
REMOVED  finance_query::AnalystEstimate
REMOVED  finance_query::AnalystRecommendation
REMOVED  finance_query::BollingerBands
REMOVED  finance_query::BullBearPowerData
REMOVED  finance_query::CikEntry
REMOVED  finance_query::ConditionValue
REMOVED  finance_query::EarningsCalendarEntry
REMOVED  finance_query::EdgarFilingRecent
REMOVED  finance_query::EdgarSearchHit
REMOVED  finance_query::EdgarSearchHitsContainer
REMOVED  finance_query::EdgarSearchResults
REMOVED  finance_query::EdgarSearchSource
REMOVED  finance_query::EdgarSearchTotal
REMOVED  finance_query::InsiderTransaction
REMOVED  finance_query::IpoCalendarEntry
REMOVED  finance_query::LogicalOperator
REMOVED  finance_query::MacdResult
REMOVED  finance_query::Operator
REMOVED  finance_query::OptionsQuote
REMOVED  finance_query::Period
REMOVED  finance_query::QueryCondition
REMOVED  finance_query::QueryGroup
REMOVED  finance_query::QueryOperand
REMOVED  finance_query::Routes
REMOVED  finance_query::ScreenerFieldExt
REMOVED  finance_query::ScreenerFilters
REMOVED  finance_query::ScreenerMatch
REMOVED  finance_query::SortType
REMOVED  finance_query::SparkData
REMOVED  finance_query::SuperTrendData
REMOVED  finance_query::Transcript
REMOVED  finance_query::TranscriptWithMeta
REMOVED  finance_query::adapters::alphavantage::init
REMOVED  finance_query::adapters::alphavantage::init_with_timeout
REMOVED  finance_query::adapters::alphavantage::models::EarningsCalendarEntryDTO
REMOVED  finance_query::adapters::alphavantage::models::IpoCalendarEntryDTO
REMOVED  finance_query::adapters::cftc::futures::fetch_commitments_of_traders_response
REMOVED  finance_query::adapters::coingecko::coin
REMOVED  finance_query::adapters::coingecko::coins
REMOVED  finance_query::adapters::coingecko::discovery::fetch_symbol_search_response
REMOVED  finance_query::adapters::coingecko::fetch_crypto_global_response
REMOVED  finance_query::adapters::coingecko::fetch_crypto_trending_response
REMOVED  finance_query::adapters::edgar::archive
REMOVED  finance_query::adapters::edgar::company_facts
REMOVED  finance_query::adapters::edgar::filing_index
REMOVED  finance_query::adapters::edgar::init
REMOVED  finance_query::adapters::edgar::init_with_config
REMOVED  finance_query::adapters::edgar::init_with_rate
REMOVED  finance_query::adapters::edgar::resolve_cik
REMOVED  finance_query::adapters::edgar::search
REMOVED  finance_query::adapters::edgar::submissions
REMOVED  finance_query::adapters::fmp::corporate::insider_trading::InsiderTradeDTO
REMOVED  finance_query::adapters::fmp::fundamentals::estimates::AnalystEstimateDTO
REMOVED  finance_query::adapters::fmp::fundamentals::estimates::AnalystRecommendationDTO
REMOVED  finance_query::adapters::fmp::init
REMOVED  finance_query::adapters::fmp::init_with_timeout
REMOVED  finance_query::adapters::fred::init
REMOVED  finance_query::adapters::fred::init_with_timeout
REMOVED  finance_query::adapters::fred::models::ReleaseDate
REMOVED  finance_query::adapters::fred::release_dates
REMOVED  finance_query::adapters::fred::series
REMOVED  finance_query::adapters::fred::treasury_yields
REMOVED  finance_query::adapters::gdelt::corporate::fetch_news_response
REMOVED  finance_query::adapters::polygon::init
REMOVED  finance_query::adapters::polygon::init_with_timeout
REMOVED  finance_query::adapters::yahoo::discovery::lookup::LookupOptions
REMOVED  finance_query::adapters::yahoo::discovery::lookup::LookupType
REMOVED  finance_query::adapters::yahoo::discovery::search::SearchOptions
REMOVED  finance_query::alphavantage::init_with_timeout
REMOVED  finance_query::analyst_estimates
REMOVED  finance_query::analyst_recommendations
REMOVED  finance_query::atr
REMOVED  finance_query::backtesting::PendingOrder
REMOVED  finance_query::backtesting::SizingContext
REMOVED  finance_query::backtesting::SuperTrendFollow
REMOVED  finance_query::backtesting::condition::AboveRef
REMOVED  finance_query::backtesting::condition::BelowRef
REMOVED  finance_query::backtesting::condition::CrossesAboveRef
REMOVED  finance_query::backtesting::condition::CrossesBelowRef
REMOVED  finance_query::backtesting::condition::comparison::AboveRef
REMOVED  finance_query::backtesting::condition::comparison::BelowRef
REMOVED  finance_query::backtesting::condition::comparison::CrossesAboveRef
REMOVED  finance_query::backtesting::condition::comparison::CrossesBelowRef
REMOVED  finance_query::backtesting::config::BacktestConfig::calculate_position_size
REMOVED  finance_query::backtesting::config::sizing::SizingContext
REMOVED  finance_query::backtesting::portfolio::RebalanceMode
REMOVED  finance_query::backtesting::portfolio::config::RebalanceMode
REMOVED  finance_query::backtesting::refs::AlmaConfig
REMOVED  finance_query::backtesting::refs::BearPowerRef
REMOVED  finance_query::backtesting::refs::BollingerConfig
REMOVED  finance_query::backtesting::refs::BullPowerRef
REMOVED  finance_query::backtesting::refs::DonchianConfig
REMOVED  finance_query::backtesting::refs::GapPct
REMOVED  finance_query::backtesting::refs::KeltnerConfig
REMOVED  finance_query::backtesting::refs::ParabolicSarConfig
REMOVED  finance_query::backtesting::refs::PriceChangePct
REMOVED  finance_query::backtesting::refs::StochasticRsiRef
REMOVED  finance_query::backtesting::refs::SupertrendUptrendRef
REMOVED  finance_query::backtesting::refs::bear_power
REMOVED  finance_query::backtesting::refs::bollinger
REMOVED  finance_query::backtesting::refs::bull_power
REMOVED  finance_query::backtesting::refs::donchian
REMOVED  finance_query::backtesting::refs::elder_bear_power
REMOVED  finance_query::backtesting::refs::elder_bull_power
REMOVED  finance_query::backtesting::refs::gap_pct
REMOVED  finance_query::backtesting::refs::ichimoku::ichimoku_custom
REMOVED  finance_query::backtesting::refs::ichimoku_custom
REMOVED  finance_query::backtesting::refs::keltner
REMOVED  finance_query::backtesting::refs::mcginley
REMOVED  finance_query::backtesting::refs::moving_averages::AlmaConfig
REMOVED  finance_query::backtesting::refs::moving_averages::mcginley
REMOVED  finance_query::backtesting::refs::oscillators::StochasticRsiRef
REMOVED  finance_query::backtesting::refs::power::BearPowerRef
REMOVED  finance_query::backtesting::refs::power::BullPowerRef
REMOVED  finance_query::backtesting::refs::power::bear_power
REMOVED  finance_query::backtesting::refs::power::bull_power
REMOVED  finance_query::backtesting::refs::power::elder_bear_power
REMOVED  finance_query::backtesting::refs::power::elder_bull_power
REMOVED  finance_query::backtesting::refs::price::GapPct
REMOVED  finance_query::backtesting::refs::price::PriceChangePct
REMOVED  finance_query::backtesting::refs::price::gap_pct
REMOVED  finance_query::backtesting::refs::price::price_change_pct
REMOVED  finance_query::backtesting::refs::price_change_pct
REMOVED  finance_query::backtesting::refs::trend::ParabolicSarConfig
REMOVED  finance_query::backtesting::refs::trend::SupertrendUptrendRef
REMOVED  finance_query::backtesting::refs::volatility::BollingerConfig
REMOVED  finance_query::backtesting::refs::volatility::DonchianConfig
REMOVED  finance_query::backtesting::refs::volatility::KeltnerConfig
REMOVED  finance_query::backtesting::refs::volatility::bollinger
REMOVED  finance_query::backtesting::refs::volatility::donchian
REMOVED  finance_query::backtesting::refs::volatility::keltner
REMOVED  finance_query::backtesting::result::metrics::PerformanceMetrics::max_drawdown_percentage
REMOVED  finance_query::backtesting::signal::PendingOrder
REMOVED  finance_query::backtesting::strategy::StrategyContext::indicator
REMOVED  finance_query::backtesting::strategy::StrategyContext::indicator_prev
REMOVED  finance_query::backtesting::strategy::SuperTrendFollow
REMOVED  finance_query::backtesting::strategy::ensemble::EnsembleStrategy::build
REMOVED  finance_query::backtesting::strategy::prebuilt::SuperTrendFollow
REMOVED  finance_query::cftc::CommitmentsOfTraders
REMOVED  finance_query::cftc::CotObservation
REMOVED  finance_query::constants::enums::frequency::Frequency
REMOVED  finance_query::constants::enums::interval::Interval
REMOVED  finance_query::constants::enums::interval::Interval::as_str
REMOVED  finance_query::constants::enums::region::Region
REMOVED  finance_query::constants::enums::region::Region::utc_offset_secs
REMOVED  finance_query::constants::enums::statement_type::StatementType
REMOVED  finance_query::constants::enums::time_range::TimeRange
REMOVED  finance_query::constants::enums::time_range::TimeRange::as_str
REMOVED  finance_query::constants::enums::time_range::TimeRange::default_interval
REMOVED  finance_query::constants::enums::value_format::ValueFormat
REMOVED  finance_query::constants::exchange_codes::ExchangeCode
REMOVED  finance_query::constants::indices::Region
REMOVED  finance_query::constants::industries::Industry
REMOVED  finance_query::constants::industries::Industry::as_slug
REMOVED  finance_query::constants::screeners::Screener
REMOVED  finance_query::constants::sectors::Sector
REMOVED  finance_query::crypto
REMOVED  finance_query::crypto::CoinQuote
REMOVED  finance_query::crypto::GlobalCryptoStats
REMOVED  finance_query::crypto::SymbolMatch
REMOVED  finance_query::crypto::TrendingCoin
REMOVED  finance_query::crypto::coin
REMOVED  finance_query::crypto::coins
REMOVED  finance_query::crypto::global
REMOVED  finance_query::crypto::search
REMOVED  finance_query::crypto::trending
REMOVED  finance_query::defi
REMOVED  finance_query::defi::ChainAllocation
REMOVED  finance_query::defi::ChainTvl
REMOVED  finance_query::defi::ProtocolTvl
REMOVED  finance_query::defi::StablecoinSupply
REMOVED  finance_query::defi::TvlPoint
REMOVED  finance_query::defi::chains
REMOVED  finance_query::defi::stablecoins
REMOVED  finance_query::domains::crypto::CryptoCoin::tvl_history
REMOVED  finance_query::domains::economic::EconomicCatalog::treasury_auctions
REMOVED  finance_query::domains::economic::EconomicIndicator::series
REMOVED  finance_query::domains::forex::ForexPair::quote
REMOVED  finance_query::domains::futures::FuturesContract::commitments_of_traders
REMOVED  finance_query::domains::indices::Index::constituents
REMOVED  finance_query::domains::market::Market::crypto_global
REMOVED  finance_query::domains::market::Market::crypto_trending
REMOVED  finance_query::earnings_calendar
REMOVED  finance_query::edgar::init_with_config
REMOVED  finance_query::edgar::init_with_rate
REMOVED  finance_query::finance::AnalystEstimate
REMOVED  finance_query::finance::AnalystRecommendation
REMOVED  finance_query::finance::EarningsCalendarEntry
REMOVED  finance_query::finance::InsiderTransaction
REMOVED  finance_query::finance::IpoCalendarEntry
REMOVED  finance_query::finance::LookupOptions
REMOVED  finance_query::finance::LookupType
REMOVED  finance_query::finance::Period
REMOVED  finance_query::finance::SearchOptions
REMOVED  finance_query::finance::analyst_estimates
REMOVED  finance_query::finance::analyst_recommendations
REMOVED  finance_query::finance::earnings_calendar
REMOVED  finance_query::finance::earnings_transcript
REMOVED  finance_query::finance::earnings_transcripts
REMOVED  finance_query::finance::insider_trading
REMOVED  finance_query::finance::ipo_calendar
REMOVED  finance_query::finance::symbol_sentiment
REMOVED  finance_query::fmp::init_with_timeout
REMOVED  finance_query::fred::MacroObservation
REMOVED  finance_query::fred::ReleaseDate
REMOVED  finance_query::fred::init_with_timeout
REMOVED  finance_query::gdelt::News
REMOVED  finance_query::indicators::BollingerBands
REMOVED  finance_query::indicators::BullBearPowerData
REMOVED  finance_query::indicators::BullBearPowerResult
REMOVED  finance_query::indicators::Indicator::warmup_bars
REMOVED  finance_query::indicators::IndicatorType
REMOVED  finance_query::indicators::SuperTrendData
REMOVED  finance_query::indicators::SuperTrendResult
REMOVED  finance_query::indicators::bollinger::BollingerBands
REMOVED  finance_query::indicators::bull_bear_power
REMOVED  finance_query::indicators::bull_bear_power::BullBearPowerResult
REMOVED  finance_query::indicators::bull_bear_power::bull_bear_power
REMOVED  finance_query::indicators::summary::BullBearPowerData
REMOVED  finance_query::indicators::summary::SuperTrendData
REMOVED  finance_query::indicators::supertrend::SuperTrendResult
REMOVED  finance_query::insider_trading
REMOVED  finance_query::ipo_calendar
REMOVED  finance_query::models::calendar::CalendarEvent
REMOVED  finance_query::models::calendar::EventKind
REMOVED  finance_query::models::calendar::market::CalendarDetail
REMOVED  finance_query::models::calendar::market::CalendarKind
REMOVED  finance_query::models::calendar::market::MarketCalendarEntry
REMOVED  finance_query::models::chart::candle::Candle
REMOVED  finance_query::models::chart::data::Chart
REMOVED  finance_query::models::chart::data::Chart::pivot_points
REMOVED  finance_query::models::chart::dividend_analytics::DividendAnalytics
REMOVED  finance_query::models::chart::events::CapitalGain
REMOVED  finance_query::models::chart::events::ChartEvents
REMOVED  finance_query::models::chart::events::Dividend
REMOVED  finance_query::models::chart::events::Split
REMOVED  finance_query::models::chart::meta::ChartMeta
REMOVED  finance_query::models::chart::spark::Spark
REMOVED  finance_query::models::chart::stock_bars::PriceAdjustment
REMOVED  finance_query::models::chart::stock_bars::StockBar
REMOVED  finance_query::models::chart::stock_bars::StockBarsRequest
REMOVED  finance_query::models::chart::stock_bars::StockBarsRequest::with_sort
REMOVED  finance_query::models::commodities::CommodityQuote
REMOVED  finance_query::models::corporate::asset_profile::AssetProfile
REMOVED  finance_query::models::corporate::asset_profile::CompanyOfficer
REMOVED  finance_query::models::corporate::calendar_events::CalendarEvents
REMOVED  finance_query::models::corporate::calendar_events::EarningsCalendar
REMOVED  finance_query::models::corporate::earnings::Earnings
REMOVED  finance_query::models::corporate::earnings::EarningsChart
REMOVED  finance_query::models::corporate::earnings::FinancialsChart
REMOVED  finance_query::models::corporate::earnings::QuarterlyEarnings
REMOVED  finance_query::models::corporate::earnings::QuarterlyFinancials
REMOVED  finance_query::models::corporate::earnings::YearlyFinancials
REMOVED  finance_query::models::corporate::earnings_history::EarningsHistory
REMOVED  finance_query::models::corporate::earnings_history::EarningsHistoryEntry
REMOVED  finance_query::models::corporate::earnings_transcript::EarningsTranscript
REMOVED  finance_query::models::corporate::earnings_trend::EarningsEstimate
REMOVED  finance_query::models::corporate::earnings_trend::EarningsTrend
REMOVED  finance_query::models::corporate::earnings_trend::EarningsTrendPeriod
REMOVED  finance_query::models::corporate::earnings_trend::EpsRevisions
REMOVED  finance_query::models::corporate::earnings_trend::EpsTrend
REMOVED  finance_query::models::corporate::earnings_trend::RevenueEstimate
REMOVED  finance_query::models::corporate::equity_performance::Benchmark
REMOVED  finance_query::models::corporate::equity_performance::EquityPerformance
REMOVED  finance_query::models::corporate::equity_performance::PerformanceOverview
REMOVED  finance_query::models::corporate::fund_ownership::FundOwner
REMOVED  finance_query::models::corporate::fund_ownership::FundOwnership
REMOVED  finance_query::models::corporate::fund_performance::AnnualReturn
REMOVED  finance_query::models::corporate::fund_performance::AnnualTotalReturns
REMOVED  finance_query::models::corporate::fund_performance::FundPerformance
REMOVED  finance_query::models::corporate::fund_performance::PastQuarterlyReturns
REMOVED  finance_query::models::corporate::fund_performance::PerformanceOverview
REMOVED  finance_query::models::corporate::fund_performance::PerformanceOverviewCat
REMOVED  finance_query::models::corporate::fund_performance::RiskOverviewStatistics
REMOVED  finance_query::models::corporate::fund_performance::RiskOverviewStatisticsCat
REMOVED  finance_query::models::corporate::fund_performance::RiskStatistic
REMOVED  finance_query::models::corporate::fund_performance::TrailingReturns
REMOVED  finance_query::models::corporate::fund_performance::TrailingReturnsCat
REMOVED  finance_query::models::corporate::fund_performance::TrailingReturnsNav
REMOVED  finance_query::models::corporate::fund_profile::FeesExpenses
REMOVED  finance_query::models::corporate::fund_profile::FeesExpensesCat
REMOVED  finance_query::models::corporate::fund_profile::FundProfile
REMOVED  finance_query::models::corporate::fund_profile::ManagementInfo
REMOVED  finance_query::models::corporate::governance::EmployeeCount
REMOVED  finance_query::models::corporate::governance::ExecutiveCompensation
REMOVED  finance_query::models::corporate::insider_holders::InsiderHolder
REMOVED  finance_query::models::corporate::insider_holders::InsiderHolders
REMOVED  finance_query::models::corporate::insider_transactions::InsiderTransaction
REMOVED  finance_query::models::corporate::insider_transactions::InsiderTransactions
REMOVED  finance_query::models::corporate::institution_ownership::InstitutionOwner
REMOVED  finance_query::models::corporate::institution_ownership::InstitutionOwnership
REMOVED  finance_query::models::corporate::major_holders_breakdown::MajorHoldersBreakdown
REMOVED  finance_query::models::corporate::net_share_purchase_activity::NetSharePurchaseActivity
REMOVED  finance_query::models::corporate::news::scraped::News
REMOVED  finance_query::models::corporate::press_release::PressRelease
REMOVED  finance_query::models::corporate::recommendation::data::Recommendation
REMOVED  finance_query::models::corporate::recommendation::symbol::SimilarSymbol
REMOVED  finance_query::models::corporate::recommendation_trend::RecommendationPeriod
REMOVED  finance_query::models::corporate::recommendation_trend::RecommendationTrend
REMOVED  finance_query::models::corporate::sec_filings::SecExhibit
REMOVED  finance_query::models::corporate::sec_filings::SecFiling
REMOVED  finance_query::models::corporate::sec_filings::SecFilings
REMOVED  finance_query::models::corporate::summary_profile::SummaryProfile
REMOVED  finance_query::models::corporate::top_holdings::BondRating
REMOVED  finance_query::models::corporate::top_holdings::EquityHoldings
REMOVED  finance_query::models::corporate::top_holdings::Holding
REMOVED  finance_query::models::corporate::top_holdings::SectorWeighting
REMOVED  finance_query::models::corporate::top_holdings::TopHoldings
REMOVED  finance_query::models::corporate::transcript::Paragraph
REMOVED  finance_query::models::corporate::transcript::Sentence
REMOVED  finance_query::models::corporate::transcript::SpeakerData
REMOVED  finance_query::models::corporate::transcript::SpeakerMapping
REMOVED  finance_query::models::corporate::transcript::Transcript
REMOVED  finance_query::models::corporate::transcript::TranscriptContent
REMOVED  finance_query::models::corporate::transcript::TranscriptData
REMOVED  finance_query::models::corporate::transcript::TranscriptMetadata
REMOVED  finance_query::models::corporate::transcript::TranscriptWithMeta
REMOVED  finance_query::models::corporate::transcript::Word
REMOVED  finance_query::models::corporate::upgrade_downgrade_history::GradeChange
REMOVED  finance_query::models::corporate::upgrade_downgrade_history::UpgradeDowngradeHistory
REMOVED  finance_query::models::crypto::CoinQuote
REMOVED  finance_query::models::crypto::CryptoQuote
REMOVED  finance_query::models::crypto::GlobalCryptoStats
REMOVED  finance_query::models::crypto::TrendingCoin
REMOVED  finance_query::models::crypto::defi::ChainAllocation
REMOVED  finance_query::models::crypto::defi::ChainTvl
REMOVED  finance_query::models::crypto::defi::ProtocolTvl
REMOVED  finance_query::models::crypto::defi::StablecoinSupply
REMOVED  finance_query::models::crypto::defi::TvlPoint
REMOVED  finance_query::models::discovery::figi::MappingFilter
REMOVED  finance_query::models::discovery::figi::SecurityIdKind
REMOVED  finance_query::models::discovery::figi::SecurityMapping
REMOVED  finance_query::models::discovery::listings::StockListing
REMOVED  finance_query::models::discovery::listings::StockListingRequest
REMOVED  finance_query::models::discovery::listings::StockType
REMOVED  finance_query::models::discovery::listings::TickerChange
REMOVED  finance_query::models::discovery::lookup::quote::LookupQuote
REMOVED  finance_query::models::discovery::lookup::response::LookupResults
REMOVED  finance_query::models::discovery::reference::ExchangeInfo
REMOVED  finance_query::models::discovery::reference::ScreenerFilters
REMOVED  finance_query::models::discovery::reference::ScreenerFilters::new
REMOVED  finance_query::models::discovery::reference::ScreenerMatch
REMOVED  finance_query::models::discovery::reference::SymbolDetails
REMOVED  finance_query::models::discovery::reference::SymbolMatch
REMOVED  finance_query::models::discovery::screeners::condition::ConditionValue
REMOVED  finance_query::models::discovery::screeners::condition::LogicalOperator
REMOVED  finance_query::models::discovery::screeners::condition::Operator
REMOVED  finance_query::models::discovery::screeners::condition::QueryCondition
REMOVED  finance_query::models::discovery::screeners::condition::QueryGroup
REMOVED  finance_query::models::discovery::screeners::condition::QueryOperand
REMOVED  finance_query::models::discovery::screeners::condition::ScreenerField
REMOVED  finance_query::models::discovery::screeners::condition::ScreenerFieldExt
REMOVED  finance_query::models::discovery::screeners::fields::EquityField
REMOVED  finance_query::models::discovery::screeners::fields::FundField
REMOVED  finance_query::models::discovery::screeners::query::EquityScreenerQuery
REMOVED  finance_query::models::discovery::screeners::query::FundScreenerQuery
REMOVED  finance_query::models::discovery::screeners::query::QuoteType
REMOVED  finance_query::models::discovery::screeners::query::ScreenerQuery
REMOVED  finance_query::models::discovery::screeners::query::ScreenerQuery::add_or_conditions
REMOVED  finance_query::models::discovery::screeners::query::SortType
REMOVED  finance_query::models::discovery::screeners::quote::ScreenerQuote
REMOVED  finance_query::models::discovery::screeners::response::ScreenerResults
REMOVED  finance_query::models::discovery::screeners::values::ScreenerFundCategory
REMOVED  finance_query::models::discovery::screeners::values::ScreenerPeerGroup
REMOVED  finance_query::models::discovery::search::news::SearchNews
REMOVED  finance_query::models::discovery::search::news::SearchNewsList
REMOVED  finance_query::models::discovery::search::quote::SearchQuote
REMOVED  finance_query::models::discovery::search::quote::SearchQuotes
REMOVED  finance_query::models::discovery::search::research::ResearchReport
REMOVED  finance_query::models::discovery::search::research::ResearchReports
REMOVED  finance_query::models::discovery::search::response::SearchResults
REMOVED  finance_query::models::discovery::search::thumbnail::NewsThumbnail
REMOVED  finance_query::models::discovery::search::thumbnail::ThumbnailResolution
REMOVED  finance_query::models::discovery::trending::response::TrendingQuote
REMOVED  finance_query::models::economic::EconomicSeries
REMOVED  finance_query::models::economic::MacroObservation
REMOVED  finance_query::models::economic::MacroSeries
REMOVED  finance_query::models::economic::TreasuryYield
REMOVED  finance_query::models::economic::auctions::TreasuryAuction
REMOVED  finance_query::models::economic::auctions::TreasuryAuctionQuery
REMOVED  finance_query::models::economic::auctions::TreasuryAuctionQuery::new
REMOVED  finance_query::models::economic::auctions::UpcomingAuction
REMOVED  finance_query::models::economic::catalog::EconomicCategory
REMOVED  finance_query::models::economic::catalog::EconomicRelease
REMOVED  finance_query::models::economic::catalog::EconomicSeriesMatch
REMOVED  finance_query::models::filings::cik::CikEntry
REMOVED  finance_query::models::filings::company_facts::CompanyFacts
REMOVED  finance_query::models::filings::company_facts::FactConcept
REMOVED  finance_query::models::filings::company_facts::FactUnit
REMOVED  finance_query::models::filings::company_facts::FactsByTaxonomy
REMOVED  finance_query::models::filings::filing_index::EdgarFilingIndex
REMOVED  finance_query::models::filings::filing_index::EdgarFilingIndexDirectory
REMOVED  finance_query::models::filings::filing_index::EdgarFilingIndexItem
REMOVED  finance_query::models::filings::full_text::FilingSearchFilters
REMOVED  finance_query::models::filings::full_text::FilingSearchHit
REMOVED  finance_query::models::filings::ownership::CongressionalTrade
REMOVED  finance_query::models::filings::ownership::FailToDeliver
REMOVED  finance_query::models::filings::ownership::InsiderTrade
REMOVED  finance_query::models::filings::ownership::InstitutionalHolding
REMOVED  finance_query::models::filings::provider::ProviderFiling
REMOVED  finance_query::models::filings::provider::ProviderFilings
REMOVED  finance_query::models::filings::search::EdgarSearchHit
REMOVED  finance_query::models::filings::search::EdgarSearchHitsContainer
REMOVED  finance_query::models::filings::search::EdgarSearchResults
REMOVED  finance_query::models::filings::search::EdgarSearchSource
REMOVED  finance_query::models::filings::search::EdgarSearchTotal
REMOVED  finance_query::models::filings::sections::FilingSection
REMOVED  finance_query::models::filings::sections::FilingSectionForm
REMOVED  finance_query::models::filings::sections::RiskFactor
REMOVED  finance_query::models::filings::submissions::EdgarFiling
REMOVED  finance_query::models::filings::submissions::EdgarFilingFile
REMOVED  finance_query::models::filings::submissions::EdgarFilingRecent
REMOVED  finance_query::models::filings::submissions::EdgarFilingRecent::to_filings
REMOVED  finance_query::models::filings::submissions::EdgarFilings
REMOVED  finance_query::models::filings::submissions::EdgarSubmissions
REMOVED  finance_query::models::forex::ForexQuote
REMOVED  finance_query::models::format::Both
REMOVED  finance_query::models::format::Format
REMOVED  finance_query::models::format::Pretty
REMOVED  finance_query::models::format::Raw
REMOVED  finance_query::models::format::sealed::Sealed
REMOVED  finance_query::models::fundamentals::balance_sheet_history::BalanceSheetHistory
REMOVED  finance_query::models::fundamentals::balance_sheet_history::BalanceSheetHistoryQuarterly
REMOVED  finance_query::models::fundamentals::cashflow_statement_history::CashflowStatementHistory
REMOVED  finance_query::models::fundamentals::cashflow_statement_history::CashflowStatementHistoryQuarterly
REMOVED  finance_query::models::fundamentals::company_profile::CompanyProfile
REMOVED  finance_query::models::fundamentals::consensus::PriceTargetConsensus
REMOVED  finance_query::models::fundamentals::consensus::PriceTargetSummary
REMOVED  finance_query::models::fundamentals::consensus::RatingConsensus
REMOVED  finance_query::models::fundamentals::default_key_statistics::DefaultKeyStatistics
REMOVED  finance_query::models::fundamentals::earnings_surprise::EarningsSurprise
REMOVED  finance_query::models::fundamentals::etf::EtfCountryWeighting
REMOVED  finance_query::models::fundamentals::etf::EtfHolding
REMOVED  finance_query::models::fundamentals::etf::EtfProfile
REMOVED  finance_query::models::fundamentals::etf::EtfSectorWeighting
REMOVED  finance_query::models::fundamentals::financial_data::FinancialData
REMOVED  finance_query::models::fundamentals::grading_history::GradingAction
REMOVED  finance_query::models::fundamentals::income_statement_history::IncomeStatementHistory
REMOVED  finance_query::models::fundamentals::income_statement_history::IncomeStatementHistoryQuarterly
REMOVED  finance_query::models::fundamentals::response::FinancialStatement
REMOVED  finance_query::models::fundamentals::short_activity::ShareFloat
REMOVED  finance_query::models::fundamentals::short_activity::ShortInterest
REMOVED  finance_query::models::fundamentals::short_activity::ShortVolume
REMOVED  finance_query::models::fundamentals::summary_detail::SummaryDetail
REMOVED  finance_query::models::fundamentals::ttm::FinancialRatiosTtm
REMOVED  finance_query::models::fundamentals::ttm::KeyMetricsTtm
REMOVED  finance_query::models::futures::FuturesQuote
REMOVED  finance_query::models::futures::cot::CommitmentsOfTraders
REMOVED  finance_query::models::futures::cot::CotObservation
REMOVED  finance_query::models::indices::IndexConstituent
REMOVED  finance_query::models::indices::IndexConstituentChange
REMOVED  finance_query::models::indices::IndexQuote
REMOVED  finance_query::models::indices::MajorIndex
REMOVED  finance_query::models::market::currencies::response::Currency
REMOVED  finance_query::models::market::exchanges::Exchange
REMOVED  finance_query::models::market::hours::response::MarketHours
REMOVED  finance_query::models::market::hours::response::MarketTime
REMOVED  finance_query::models::market::index_trend::IndexTrend
REMOVED  finance_query::models::market::index_trend::IndustryTrend
REMOVED  finance_query::models::market::index_trend::SectorTrend
REMOVED  finance_query::models::market::index_trend::TrendEstimate
REMOVED  finance_query::models::market::industries::response::BenchmarkPerformance
REMOVED  finance_query::models::market::industries::response::GrowthCompany
REMOVED  finance_query::models::market::industries::response::IndustryCompany
REMOVED  finance_query::models::market::industries::response::IndustryData
REMOVED  finance_query::models::market::industries::response::IndustryOverview
REMOVED  finance_query::models::market::industries::response::IndustryPerformance
REMOVED  finance_query::models::market::industries::response::PerformingCompany
REMOVED  finance_query::models::market::industries::response::ResearchReport
REMOVED  finance_query::models::market::market_summary::response::MarketSummaryQuote
REMOVED  finance_query::models::market::market_summary::response::SparkData
REMOVED  finance_query::models::market::performance::IndustryPe
REMOVED  finance_query::models::market::performance::MoverDirection
REMOVED  finance_query::models::market::performance::MoverQuote
REMOVED  finance_query::models::market::performance::SectorPe
REMOVED  finance_query::models::market::performance::SectorPerformance
REMOVED  finance_query::models::market::performance::SectorPerformanceHistory
REMOVED  finance_query::models::market::sectors::response::ResearchReport
REMOVED  finance_query::models::market::sectors::response::SectorCompany
REMOVED  finance_query::models::market::sectors::response::SectorData
REMOVED  finance_query::models::market::sectors::response::SectorETF
REMOVED  finance_query::models::market::sectors::response::SectorIndustry
REMOVED  finance_query::models::market::sectors::response::SectorMutualFund
REMOVED  finance_query::models::market::sectors::response::SectorOverview
REMOVED  finance_query::models::market::sectors::response::SectorPerformance
REMOVED  finance_query::models::options::chain::OptionChain
REMOVED  finance_query::models::options::chain::OptionsQuote
REMOVED  finance_query::models::options::contract::Contracts
REMOVED  finance_query::models::options::contract::OptionContract
REMOVED  finance_query::models::options::response::Options
REMOVED  finance_query::models::pagination::PageCursor
REMOVED  finance_query::models::pagination::PageCursor::continuation
REMOVED  finance_query::models::pagination::ProviderPage
REMOVED  finance_query::models::quote::data::Quote
REMOVED  finance_query::models::quote::data::Quote::as_raw
REMOVED  finance_query::models::quote::data::Quote::into_pretty
REMOVED  finance_query::models::quote::data::Quote::into_raw
REMOVED  finance_query::models::quote::formatted_value::FormattedValue
REMOVED  finance_query::models::quote::price::Price
REMOVED  finance_query::models::quote::quote_type::QuoteTypeData
REMOVED  finance_query::models::quote::response::QuoteSummaryResponse
REMOVED  finance_query::models::quote::snapshot::AssetClass
REMOVED  finance_query::models::quote::snapshot::MarketSnapshot
REMOVED  finance_query::models::sentiment::SymbolSentiment
REMOVED  finance_query::models::sentiment::response::FearAndGreed
REMOVED  finance_query::models::sentiment::response::FearGreedLabel
REMOVED  finance_query::models::sentiment::score::Sentiment
REMOVED  finance_query::models::sentiment::score::Sentiment::neutral
REMOVED  finance_query::models::sentiment::score::SentimentLabel
REMOVED  finance_query::models::sentiment::score::analyze
REMOVED  finance_query::patterns
REMOVED  finance_query::polygon
REMOVED  finance_query::polygon::init
REMOVED  finance_query::polygon::init_with_timeout
REMOVED  finance_query::providers::adapter::ProviderCore
REMOVED  finance_query::providers::adapter::dispatch::ProviderAdapter
REMOVED  finance_query::providers::adapter::equity::ChartProvider
REMOVED  finance_query::providers::adapter::equity::CorporateProvider
REMOVED  finance_query::providers::adapter::equity::FilingsProvider
REMOVED  finance_query::providers::adapter::equity::FundamentalsProvider
REMOVED  finance_query::providers::adapter::equity::OptionsProvider
REMOVED  finance_query::providers::adapter::equity::QuoteProvider
REMOVED  finance_query::providers::adapter::markets::CalendarProvider
REMOVED  finance_query::providers::adapter::markets::CommoditiesProvider
REMOVED  finance_query::providers::adapter::markets::CryptoProvider
REMOVED  finance_query::providers::adapter::markets::DiscoveryProvider
REMOVED  finance_query::providers::adapter::markets::EconomicProvider
REMOVED  finance_query::providers::adapter::markets::ForexProvider
REMOVED  finance_query::providers::adapter::markets::FuturesProvider
REMOVED  finance_query::providers::adapter::markets::IndicesProvider
REMOVED  finance_query::providers::adapter::markets::MarketProvider
REMOVED  finance_query::providers::capability::Capability
REMOVED  finance_query::providers::capability::Capability::name
REMOVED  finance_query::providers::config::Providers::from_set
REMOVED  finance_query::providers::config::Providers::health
REMOVED  finance_query::providers::config::Providers::ticker
REMOVED  finance_query::providers::config::Providers::tickers
REMOVED  finance_query::providers::config::ProvidersBuilder::endpoint
REMOVED  finance_query::providers::config::ProvidersBuilder::requests_per_minute
REMOVED  finance_query::providers::config::ProvidersBuilder::retry
REMOVED  finance_query::providers::health::ProviderHealth
REMOVED  finance_query::providers::operation::Operation
REMOVED  finance_query::providers::operation::Operation::capability
REMOVED  finance_query::providers::provider::CustomId
REMOVED  finance_query::providers::provider::Provider
REMOVED  finance_query::providers::provider::Provider::capabilities
REMOVED  finance_query::providers::provider::Provider::custom
REMOVED  finance_query::providers::retry::RetryPolicy
REMOVED  finance_query::providers::retry::RetryPolicy::base_delay
REMOVED  finance_query::providers::retry::RetryPolicy::jitter
REMOVED  finance_query::providers::retry::RetryPolicy::max_delay
REMOVED  finance_query::providers::retry::RetryPolicy::max_retry_after
REMOVED  finance_query::providers::retry::RetryPolicy::multiplier
REMOVED  finance_query::providers::routes::Fetch
REMOVED  finance_query::providers::routes::Routes
REMOVED  finance_query::streaming::AssetClass
REMOVED  finance_query::streaming::OptionType
REMOVED  finance_query::streaming::QuoteType
REMOVED  finance_query::streaming::StreamError
REMOVED  finance_query::streaming::StreamResult
REMOVED  finance_query::streaming::book::DepthStream
REMOVED  finance_query::streaming::book::DepthStreamBuilder
REMOVED  finance_query::streaming::book::DepthStreamBuilder::max_reconnect_attempts
REMOVED  finance_query::streaming::client::PriceSource
REMOVED  finance_query::streaming::client::PriceStreamBuilder
REMOVED  finance_query::streaming::client::PriceStreamBuilder::max_reconnect_attempts
REMOVED  finance_query::streaming::client::StreamError
REMOVED  finance_query::streaming::client::StreamResult
REMOVED  finance_query::streaming::options::OptionsChainStream
REMOVED  finance_query::streaming::options::OptionsChainStreamBuilder
REMOVED  finance_query::streaming::options::OptionsChainStreamBuilder::greeks_refresh
REMOVED  finance_query::streaming::options::OptionsChainStreamBuilder::max_reconnect_attempts
REMOVED  finance_query::streaming::polygon::AssetClass
REMOVED  finance_query::streaming::pricing::MarketHoursType
REMOVED  finance_query::streaming::pricing::MarketHoursTypeProto
REMOVED  finance_query::streaming::pricing::OptionType
REMOVED  finance_query::streaming::pricing::PriceUpdate
REMOVED  finance_query::streaming::pricing::QuoteType
REMOVED  finance_query::streaming::pricing::QuoteTypeProto
REMOVED  finance_query::streaming::trades::TradeStream
REMOVED  finance_query::streaming::trades::TradeStreamBuilder
REMOVED  finance_query::streaming::trades::TradeStreamBuilder::build
REMOVED  finance_query::streaming::trades::TradeStreamBuilder::max_reconnect_attempts
REMOVED  finance_query::symbol_sentiment
REMOVED  finance_query::ticker::core::ClientHandle
REMOVED  finance_query::ticker::core::Ticker::asset_profile
REMOVED  finance_query::ticker::core::Ticker::calendar
REMOVED  finance_query::ticker::core::Ticker::dividend_analytics
REMOVED  finance_query::ticker::core::Ticker::price
REMOVED  finance_query::ticker::core::Ticker::quote
REMOVED  finance_query::ticker::core::Ticker::recommendations
REMOVED  finance_query::ticker::core::Ticker::risk
REMOVED  finance_query::tickers::core::BatchQuotesResponse
CHANGED  finance_query::AroonData (signature)
CHANGED  finance_query::AssetClass (signature)
CHANGED  finance_query::BatchCapitalGainsResponse (signature)
CHANGED  finance_query::BatchChartsResponse (signature)
CHANGED  finance_query::BatchDividendsResponse (signature)
CHANGED  finance_query::BatchFinancialsResponse (signature)
CHANGED  finance_query::BatchIndicatorsResponse (signature)
CHANGED  finance_query::BatchNewsResponse (signature)
CHANGED  finance_query::BatchOptionsResponse (signature)
CHANGED  finance_query::BatchQuotesResponse (signature)
CHANGED  finance_query::BatchRecommendationsResponse (signature)
CHANGED  finance_query::BatchSparksResponse (signature)
CHANGED  finance_query::BatchSplitsResponse (signature)
CHANGED  finance_query::CalendarDetail (signature)
CHANGED  finance_query::CalendarEvent (signature)
CHANGED  finance_query::CalendarKind (body)
CHANGED  finance_query::Candle (signature)
CHANGED  finance_query::CandlePattern (body)
CHANGED  finance_query::CapitalGain (body)
CHANGED  finance_query::Chart (body)
CHANGED  finance_query::ChartMeta (signature)
CHANGED  finance_query::CommitmentsOfTraders (signature)
CHANGED  finance_query::Commodity (body)
CHANGED  finance_query::CommodityQuote (body)
CHANGED  finance_query::CompanyFacts (signature)
CHANGED  finance_query::CompanyProfile (signature)
CHANGED  finance_query::CongressionalTrade (signature)
CHANGED  finance_query::CotObservation (signature)
CHANGED  finance_query::CryptoCoin (body)
CHANGED  finance_query::CryptoProvider (body)
CHANGED  finance_query::CryptoQuote (signature)
CHANGED  finance_query::Discovery (body)
CHANGED  finance_query::Dividend (body)
CHANGED  finance_query::DividendAnalytics (body)
CHANGED  finance_query::EarningsSurprise (signature)
CHANGED  finance_query::EarningsTranscript (signature)
CHANGED  finance_query::EconomicIndicator (body)
CHANGED  finance_query::EconomicProvider (body)
CHANGED  finance_query::EconomicSeries (signature)
CHANGED  finance_query::EconomicSeriesMatch (signature)
CHANGED  finance_query::EdgarFiling (signature)
CHANGED  finance_query::EdgarFilingFile (signature)
CHANGED  finance_query::EdgarFilingIndexItem (body)
CHANGED  finance_query::EdgarFilings (signature)
CHANGED  finance_query::EdgarSubmissions (signature)
CHANGED  finance_query::EmployeeCount (signature)
CHANGED  finance_query::EquityField (signature)
CHANGED  finance_query::ErrorCategory (signature)
CHANGED  finance_query::EtfProfile (signature)
CHANGED  finance_query::EventKind (signature)
CHANGED  finance_query::Exchange (signature)
CHANGED  finance_query::ExchangeCode (body)
CHANGED  finance_query::ExecutiveCompensation (signature)
CHANGED  finance_query::FactConcept (signature)
CHANGED  finance_query::FactUnit (signature)
CHANGED  finance_query::FactsByTaxonomy (signature)
CHANGED  finance_query::FailToDeliver (signature)
CHANGED  finance_query::FearAndGreed (body)
CHANGED  finance_query::FearGreedLabel (body)
CHANGED  finance_query::FilingSearchFilters (signature)
CHANGED  finance_query::FilingSearchHit (signature)
CHANGED  finance_query::FilingSection (body)
CHANGED  finance_query::Filings (body)
CHANGED  finance_query::FinanceError (signature)
CHANGED  finance_query::FinancialStatement (signature)
CHANGED  finance_query::ForexPair (body)
CHANGED  finance_query::ForexQuote (body)
CHANGED  finance_query::FormattedValue (signature)
CHANGED  finance_query::Frequency (body)
CHANGED  finance_query::FundField (signature)
CHANGED  finance_query::FuturesContract (body)
CHANGED  finance_query::FuturesQuote (signature)
CHANGED  finance_query::GradingAction (signature)
CHANGED  finance_query::IchimokuData (body)
CHANGED  finance_query::Index (body)
CHANGED  finance_query::IndexConstituent (signature)
CHANGED  finance_query::IndexConstituentChange (signature)
CHANGED  finance_query::IndexQuote (body)
CHANGED  finance_query::Indicator (signature)
CHANGED  finance_query::IndicatorError (signature)
CHANGED  finance_query::IndicatorResult (signature)
CHANGED  finance_query::IndicatorsSummary (signature)
CHANGED  finance_query::Industry (signature)
CHANGED  finance_query::IndustryData (signature)
CHANGED  finance_query::IndustryPe (signature)
CHANGED  finance_query::InsiderTrade (signature)
CHANGED  finance_query::InstitutionalHolding (signature)
CHANGED  finance_query::LookupOptions (signature)
CHANGED  finance_query::LookupQuote (signature)
CHANGED  finance_query::MacdData (signature)
CHANGED  finance_query::MarketCalendar (body)
CHANGED  finance_query::MarketCalendarEntry (signature)
CHANGED  finance_query::MarketSnapshot (signature)
CHANGED  finance_query::MarketSummaryQuote (signature)
CHANGED  finance_query::MarketTime (signature)
CHANGED  finance_query::News (signature)
CHANGED  finance_query::Operation (signature)
CHANGED  finance_query::OptionChain (signature)
CHANGED  finance_query::OptionContract (signature)
CHANGED  finance_query::Options (signature)
CHANGED  finance_query::PressRelease (signature)
CHANGED  finance_query::Provider (signature)
CHANGED  finance_query::ProviderFiling (signature)
CHANGED  finance_query::ProviderPage (signature)
CHANGED  finance_query::Providers (body)
CHANGED  finance_query::Quote (signature)
CHANGED  finance_query::QuoteSummaryResponse (signature)
CHANGED  finance_query::QuoteType (signature)
CHANGED  finance_query::Recommendation (signature)
CHANGED  finance_query::ResearchReport (body)
CHANGED  finance_query::RetryPolicy (body)
CHANGED  finance_query::RiskFactor (signature)
CHANGED  finance_query::ScreenerField (signature)
CHANGED  finance_query::ScreenerFundCategory (signature)
CHANGED  finance_query::ScreenerPeerGroup (signature)
CHANGED  finance_query::ScreenerQuery (signature)
CHANGED  finance_query::ScreenerQuote (signature)
CHANGED  finance_query::ScreenerResults (signature)
CHANGED  finance_query::SearchNews (signature)
CHANGED  finance_query::SearchOptions (signature)
CHANGED  finance_query::SearchQuote (signature)
CHANGED  finance_query::SearchResults (body)
CHANGED  finance_query::SectorData (signature)
CHANGED  finance_query::SectorPe (signature)
CHANGED  finance_query::SectorPerformanceHistory (signature)
CHANGED  finance_query::ShareFloat (signature)
CHANGED  finance_query::ShortInterest (signature)
CHANGED  finance_query::ShortVolume (signature)
CHANGED  finance_query::Snapshot (body)
CHANGED  finance_query::Spark (signature)
CHANGED  finance_query::Split (body)
CHANGED  finance_query::StatementType (body)
CHANGED  finance_query::StochasticData (body)
CHANGED  finance_query::StockBar (signature)
CHANGED  finance_query::StockBarsRequest (body)
CHANGED  finance_query::StockListing (signature)
CHANGED  finance_query::StockListingRequest (body)
CHANGED  finance_query::SymbolDetails (signature)
CHANGED  finance_query::SymbolMatch (signature)
CHANGED  finance_query::SymbolSentiment (signature)
CHANGED  finance_query::Ticker (body)
CHANGED  finance_query::TickerBuilder (body)
CHANGED  finance_query::TickerChange (signature)
CHANGED  finance_query::Tickers (body)
CHANGED  finance_query::TickersBuilder (body)
CHANGED  finance_query::TreasuryAuction (signature)
CHANGED  finance_query::TreasuryAuctionQuery (signature)
CHANGED  finance_query::UpcomingAuction (signature)
CHANGED  finance_query::alphavantage::init (body)
CHANGED  finance_query::backtesting::BacktestConfig (signature)
CHANGED  finance_query::backtesting::BacktestError (signature)
CHANGED  finance_query::backtesting::BenchmarkMetrics (signature)
CHANGED  finance_query::backtesting::BollingerMeanReversion (signature)
CHANGED  finance_query::backtesting::ComparisonRow (signature)
CHANGED  finance_query::backtesting::DonchianBreakout (signature)
CHANGED  finance_query::backtesting::EnsembleMode (body)
CHANGED  finance_query::backtesting::EquityPoint (signature)
CHANGED  finance_query::backtesting::MacdSignal (signature)
CHANGED  finance_query::backtesting::MonteCarloMethod (signature)
CHANGED  finance_query::backtesting::MonteCarloResult (signature)
CHANGED  finance_query::backtesting::OptimizationReport (body)
CHANGED  finance_query::backtesting::OptimizationResult (signature)
CHANGED  finance_query::backtesting::OptimizeMetric (body)
CHANGED  finance_query::backtesting::OrderType (body)
CHANGED  finance_query::backtesting::ParamValue (body)
CHANGED  finance_query::backtesting::ParetoPoint (signature)
CHANGED  finance_query::backtesting::ParetoReport (body)
CHANGED  finance_query::backtesting::PercentileStats (signature)
CHANGED  finance_query::backtesting::PerformanceMetrics (signature)
CHANGED  finance_query::backtesting::Position (signature)
CHANGED  finance_query::backtesting::PositionSizing (signature)
CHANGED  finance_query::backtesting::RsiReversal (signature)
CHANGED  finance_query::backtesting::Signal (signature)
CHANGED  finance_query::backtesting::SignalMetadata (signature)
CHANGED  finance_query::backtesting::SignalRecord (body)
CHANGED  finance_query::backtesting::SmaCrossover (signature)
CHANGED  finance_query::backtesting::Strategy (body)
CHANGED  finance_query::backtesting::StrategyContext (signature)
CHANGED  finance_query::backtesting::Trade (signature)
CHANGED  finance_query::backtesting::WalkForwardConfig (signature)
CHANGED  finance_query::backtesting::WalkForwardReport (body)
CHANGED  finance_query::backtesting::WindowResult (signature)
CHANGED  finance_query::backtesting::comparison::BacktestComparison::ranked_by (body)
CHANGED  finance_query::backtesting::comparison::ComparisonRow (signature)
CHANGED  finance_query::backtesting::condition::Above (signature)
CHANGED  finance_query::backtesting::condition::Below (signature)
CHANGED  finance_query::backtesting::condition::Condition (body)
CHANGED  finance_query::backtesting::condition::CrossesAbove (signature)
CHANGED  finance_query::backtesting::condition::CrossesBelow (signature)
CHANGED  finance_query::backtesting::condition::HtfIndicatorSpec (body)
CHANGED  finance_query::backtesting::condition::StopLoss (signature)
CHANGED  finance_query::backtesting::condition::TakeProfit (signature)
CHANGED  finance_query::backtesting::condition::TrailingStop (signature)
CHANGED  finance_query::backtesting::condition::TrailingTakeProfit (signature)
CHANGED  finance_query::backtesting::condition::comparison::Above (signature)
CHANGED  finance_query::backtesting::condition::comparison::Below (signature)
CHANGED  finance_query::backtesting::condition::comparison::CrossesAbove (signature)
CHANGED  finance_query::backtesting::condition::comparison::CrossesBelow (signature)
CHANGED  finance_query::backtesting::condition::stop_loss (signature)
CHANGED  finance_query::backtesting::condition::take_profit (signature)
CHANGED  finance_query::backtesting::condition::threshold::StopLoss (signature)
CHANGED  finance_query::backtesting::condition::threshold::TakeProfit (signature)
CHANGED  finance_query::backtesting::condition::threshold::TrailingStop (signature)
CHANGED  finance_query::backtesting::condition::threshold::TrailingTakeProfit (signature)
CHANGED  finance_query::backtesting::condition::threshold::stop_loss (signature)
CHANGED  finance_query::backtesting::condition::threshold::take_profit (signature)
CHANGED  finance_query::backtesting::condition::threshold::trailing_stop (signature)
CHANGED  finance_query::backtesting::condition::threshold::trailing_take_profit (signature)
CHANGED  finance_query::backtesting::condition::trailing_stop (signature)
CHANGED  finance_query::backtesting::condition::trailing_take_profit (signature)
CHANGED  finance_query::backtesting::config::BacktestConfig (signature)
CHANGED  finance_query::backtesting::config::sizing::PositionSizing (signature)
CHANGED  finance_query::backtesting::engine::BacktestEngine::run_with_dividends (body)
CHANGED  finance_query::backtesting::error::BacktestError (signature)
CHANGED  finance_query::backtesting::monte_carlo::MonteCarloMethod (signature)
CHANGED  finance_query::backtesting::monte_carlo::MonteCarloResult (signature)
CHANGED  finance_query::backtesting::monte_carlo::PercentileStats (signature)
CHANGED  finance_query::backtesting::optimizer::OptimizationReport (body)
CHANGED  finance_query::backtesting::optimizer::OptimizationResult (signature)
CHANGED  finance_query::backtesting::optimizer::OptimizeMetric (body)
CHANGED  finance_query::backtesting::optimizer::ParamValue (body)
CHANGED  finance_query::backtesting::optimizer::ParetoPoint (signature)
CHANGED  finance_query::backtesting::optimizer::ParetoReport (body)
CHANGED  finance_query::backtesting::optimizer::grid::GridSearch::run (signature)
CHANGED  finance_query::backtesting::optimizer::pareto::ParetoPoint (signature)
CHANGED  finance_query::backtesting::optimizer::pareto::ParetoReport (body)
CHANGED  finance_query::backtesting::portfolio::AllocationSnapshot (signature)
CHANGED  finance_query::backtesting::portfolio::PortfolioConfig (signature)
CHANGED  finance_query::backtesting::portfolio::PortfolioResult (signature)
CHANGED  finance_query::backtesting::portfolio::SymbolData (signature)
CHANGED  finance_query::backtesting::portfolio::config::PortfolioConfig (signature)
CHANGED  finance_query::backtesting::portfolio::engine::SymbolData (signature)
CHANGED  finance_query::backtesting::portfolio::result::AllocationSnapshot (signature)
CHANGED  finance_query::backtesting::portfolio::result::PortfolioResult (signature)
CHANGED  finance_query::backtesting::position::Position (signature)
CHANGED  finance_query::backtesting::position::Position::partial_close (signature)
CHANGED  finance_query::backtesting::position::Trade (signature)
CHANGED  finance_query::backtesting::refs::AccumulationDistributionRef (signature)
CHANGED  finance_query::backtesting::refs::AdxRef (signature)
CHANGED  finance_query::backtesting::refs::AlmaRef (signature)
CHANGED  finance_query::backtesting::refs::AroonConfig (signature)
CHANGED  finance_query::backtesting::refs::AroonDownRef (signature)
CHANGED  finance_query::backtesting::refs::AroonUpRef (signature)
CHANGED  finance_query::backtesting::refs::AtrRef (signature)
CHANGED  finance_query::backtesting::refs::AwesomeOscillatorRef (signature)
CHANGED  finance_query::backtesting::refs::BalanceOfPowerRef (signature)
CHANGED  finance_query::backtesting::refs::BollingerLowerRef (signature)
CHANGED  finance_query::backtesting::refs::BollingerMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::BollingerUpperRef (signature)
CHANGED  finance_query::backtesting::refs::CciRef (signature)
CHANGED  finance_query::backtesting::refs::ChaikinOscillatorRef (signature)
CHANGED  finance_query::backtesting::refs::ChoppinessIndexRef (signature)
CHANGED  finance_query::backtesting::refs::CmfRef (signature)
CHANGED  finance_query::backtesting::refs::CmoRef (signature)
CHANGED  finance_query::backtesting::refs::CoppockCurveRef (signature)
CHANGED  finance_query::backtesting::refs::DemaRef (signature)
CHANGED  finance_query::backtesting::refs::DonchianLowerRef (signature)
CHANGED  finance_query::backtesting::refs::DonchianMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::DonchianUpperRef (signature)
CHANGED  finance_query::backtesting::refs::ElderBearPowerRef (signature)
CHANGED  finance_query::backtesting::refs::ElderBullPowerRef (signature)
CHANGED  finance_query::backtesting::refs::EmaRef (signature)
CHANGED  finance_query::backtesting::refs::HmaRef (signature)
CHANGED  finance_query::backtesting::refs::HtfCondition (body)
CHANGED  finance_query::backtesting::refs::IchimokuBaseRef (signature)
CHANGED  finance_query::backtesting::refs::IchimokuConfig (signature)
CHANGED  finance_query::backtesting::refs::IchimokuConversionRef (signature)
CHANGED  finance_query::backtesting::refs::IchimokuLaggingRef (signature)
CHANGED  finance_query::backtesting::refs::IchimokuLeadingARef (signature)
CHANGED  finance_query::backtesting::refs::IchimokuLeadingBRef (signature)
CHANGED  finance_query::backtesting::refs::IndicatorRef (body)
CHANGED  finance_query::backtesting::refs::IndicatorRefExt (body)
CHANGED  finance_query::backtesting::refs::KeltnerLowerRef (signature)
CHANGED  finance_query::backtesting::refs::KeltnerMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::KeltnerUpperRef (signature)
CHANGED  finance_query::backtesting::refs::MacdConfig (signature)
CHANGED  finance_query::backtesting::refs::MacdHistogramRef (signature)
CHANGED  finance_query::backtesting::refs::MacdLineRef (signature)
CHANGED  finance_query::backtesting::refs::MacdSignalRef (signature)
CHANGED  finance_query::backtesting::refs::McginleyDynamicRef (signature)
CHANGED  finance_query::backtesting::refs::MfiRef (signature)
CHANGED  finance_query::backtesting::refs::MomentumRef (signature)
CHANGED  finance_query::backtesting::refs::ObvRef (signature)
CHANGED  finance_query::backtesting::refs::ParabolicSarRef (signature)
CHANGED  finance_query::backtesting::refs::RocRef (signature)
CHANGED  finance_query::backtesting::refs::RsiRef (signature)
CHANGED  finance_query::backtesting::refs::SmaRef (signature)
CHANGED  finance_query::backtesting::refs::StochasticConfig (signature)
CHANGED  finance_query::backtesting::refs::StochasticDRef (signature)
CHANGED  finance_query::backtesting::refs::StochasticKRef (signature)
CHANGED  finance_query::backtesting::refs::StochasticRsiConfig (signature)
CHANGED  finance_query::backtesting::refs::StochasticRsiDRef (signature)
CHANGED  finance_query::backtesting::refs::SupertrendConfig (signature)
CHANGED  finance_query::backtesting::refs::SupertrendValueRef (signature)
CHANGED  finance_query::backtesting::refs::TemaRef (signature)
CHANGED  finance_query::backtesting::refs::TrueRangeRef (signature)
CHANGED  finance_query::backtesting::refs::VwapRef (signature)
CHANGED  finance_query::backtesting::refs::VwmaRef (signature)
CHANGED  finance_query::backtesting::refs::WilliamsRRef (signature)
CHANGED  finance_query::backtesting::refs::WmaRef (signature)
CHANGED  finance_query::backtesting::refs::accumulation_distribution (body)
CHANGED  finance_query::backtesting::refs::adx (body)
CHANGED  finance_query::backtesting::refs::atr (body)
CHANGED  finance_query::backtesting::refs::awesome_oscillator (body)
CHANGED  finance_query::backtesting::refs::balance_of_power (body)
CHANGED  finance_query::backtesting::refs::cci (body)
CHANGED  finance_query::backtesting::refs::chaikin_oscillator (body)
CHANGED  finance_query::backtesting::refs::choppiness_index (body)
CHANGED  finance_query::backtesting::refs::cmf (body)
CHANGED  finance_query::backtesting::refs::cmo (body)
CHANGED  finance_query::backtesting::refs::coppock_curve (signature)
CHANGED  finance_query::backtesting::refs::dema (body)
CHANGED  finance_query::backtesting::refs::ema (body)
CHANGED  finance_query::backtesting::refs::hma (body)
CHANGED  finance_query::backtesting::refs::htf::HtfCondition (body)
CHANGED  finance_query::backtesting::refs::ichimoku (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuBaseRef (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuConfig (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuConversionRef (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuLaggingRef (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuLeadingARef (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::IchimokuLeadingBRef (signature)
CHANGED  finance_query::backtesting::refs::ichimoku::ichimoku (signature)
CHANGED  finance_query::backtesting::refs::mfi (body)
CHANGED  finance_query::backtesting::refs::momentum (body)
CHANGED  finance_query::backtesting::refs::moving_averages::AlmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::DemaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::EmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::HmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::McginleyDynamicRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::SmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::TemaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::VwmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::WmaRef (signature)
CHANGED  finance_query::backtesting::refs::moving_averages::dema (body)
CHANGED  finance_query::backtesting::refs::moving_averages::ema (body)
CHANGED  finance_query::backtesting::refs::moving_averages::hma (body)
CHANGED  finance_query::backtesting::refs::moving_averages::sma (body)
CHANGED  finance_query::backtesting::refs::moving_averages::tema (body)
CHANGED  finance_query::backtesting::refs::moving_averages::vwma (body)
CHANGED  finance_query::backtesting::refs::moving_averages::wma (body)
CHANGED  finance_query::backtesting::refs::obv (body)
CHANGED  finance_query::backtesting::refs::oscillators::AwesomeOscillatorRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::BalanceOfPowerRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::CciRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::ChaikinOscillatorRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::CmoRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::CoppockCurveRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::MfiRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::MomentumRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::RocRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::RsiRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticConfig (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticDRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticKRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticRsiConfig (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticRsiConfig::k (signature)
CHANGED  finance_query::backtesting::refs::oscillators::StochasticRsiDRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::WilliamsRRef (signature)
CHANGED  finance_query::backtesting::refs::oscillators::awesome_oscillator (body)
CHANGED  finance_query::backtesting::refs::oscillators::balance_of_power (body)
CHANGED  finance_query::backtesting::refs::oscillators::cci (body)
CHANGED  finance_query::backtesting::refs::oscillators::chaikin_oscillator (body)
CHANGED  finance_query::backtesting::refs::oscillators::cmo (body)
CHANGED  finance_query::backtesting::refs::oscillators::coppock_curve (signature)
CHANGED  finance_query::backtesting::refs::oscillators::mfi (body)
CHANGED  finance_query::backtesting::refs::oscillators::momentum (body)
CHANGED  finance_query::backtesting::refs::oscillators::roc (body)
CHANGED  finance_query::backtesting::refs::oscillators::rsi (body)
CHANGED  finance_query::backtesting::refs::oscillators::williams_r (body)
CHANGED  finance_query::backtesting::refs::power::ElderBearPowerRef (signature)
CHANGED  finance_query::backtesting::refs::power::ElderBullPowerRef (signature)
CHANGED  finance_query::backtesting::refs::roc (body)
CHANGED  finance_query::backtesting::refs::rsi (body)
CHANGED  finance_query::backtesting::refs::sma (body)
CHANGED  finance_query::backtesting::refs::tema (body)
CHANGED  finance_query::backtesting::refs::trend::AdxRef (signature)
CHANGED  finance_query::backtesting::refs::trend::AroonConfig (signature)
CHANGED  finance_query::backtesting::refs::trend::AroonDownRef (signature)
CHANGED  finance_query::backtesting::refs::trend::AroonUpRef (signature)
CHANGED  finance_query::backtesting::refs::trend::ChoppinessIndexRef (signature)
CHANGED  finance_query::backtesting::refs::trend::MacdConfig (signature)
CHANGED  finance_query::backtesting::refs::trend::MacdHistogramRef (signature)
CHANGED  finance_query::backtesting::refs::trend::MacdLineRef (signature)
CHANGED  finance_query::backtesting::refs::trend::MacdSignalRef (signature)
CHANGED  finance_query::backtesting::refs::trend::ParabolicSarRef (signature)
CHANGED  finance_query::backtesting::refs::trend::SupertrendConfig (signature)
CHANGED  finance_query::backtesting::refs::trend::SupertrendValueRef (signature)
CHANGED  finance_query::backtesting::refs::trend::adx (body)
CHANGED  finance_query::backtesting::refs::trend::choppiness_index (body)
CHANGED  finance_query::backtesting::refs::true_range (body)
CHANGED  finance_query::backtesting::refs::volatility::AtrRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::BollingerLowerRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::BollingerMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::BollingerUpperRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::DonchianLowerRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::DonchianMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::DonchianUpperRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::KeltnerLowerRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::KeltnerMiddleRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::KeltnerUpperRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::TrueRangeRef (signature)
CHANGED  finance_query::backtesting::refs::volatility::atr (body)
CHANGED  finance_query::backtesting::refs::volatility::true_range (body)
CHANGED  finance_query::backtesting::refs::volume::AccumulationDistributionRef (signature)
CHANGED  finance_query::backtesting::refs::volume::CmfRef (signature)
CHANGED  finance_query::backtesting::refs::volume::ObvRef (signature)
CHANGED  finance_query::backtesting::refs::volume::VwapRef (signature)
CHANGED  finance_query::backtesting::refs::volume::accumulation_distribution (body)
CHANGED  finance_query::backtesting::refs::volume::cmf (body)
CHANGED  finance_query::backtesting::refs::volume::obv (body)
CHANGED  finance_query::backtesting::refs::volume::vwap (body)
CHANGED  finance_query::backtesting::refs::vwap (body)
CHANGED  finance_query::backtesting::refs::vwma (body)
CHANGED  finance_query::backtesting::refs::williams_r (body)
CHANGED  finance_query::backtesting::refs::wma (body)
CHANGED  finance_query::backtesting::result::BacktestResult::by_day_of_week (body)
CHANGED  finance_query::backtesting::result::BacktestResult::by_month (signature)
CHANGED  finance_query::backtesting::result::BacktestResult::by_year (signature)
CHANGED  finance_query::backtesting::result::EquityPoint (signature)
CHANGED  finance_query::backtesting::result::SignalRecord (body)
CHANGED  finance_query::backtesting::result::benchmark::BenchmarkMetrics (signature)
CHANGED  finance_query::backtesting::result::metrics::PerformanceMetrics (signature)
CHANGED  finance_query::backtesting::signal::OrderType (body)
CHANGED  finance_query::backtesting::signal::Signal (signature)
CHANGED  finance_query::backtesting::signal::Signal::exit (body)
CHANGED  finance_query::backtesting::signal::Signal::scale_in (signature)
CHANGED  finance_query::backtesting::signal::Signal::scale_out (signature)
CHANGED  finance_query::backtesting::signal::SignalMetadata (signature)
CHANGED  finance_query::backtesting::strategy::BollingerMeanReversion (signature)
CHANGED  finance_query::backtesting::strategy::DonchianBreakout (signature)
CHANGED  finance_query::backtesting::strategy::EnsembleMode (body)
CHANGED  finance_query::backtesting::strategy::MacdSignal (signature)
CHANGED  finance_query::backtesting::strategy::RsiReversal (signature)
CHANGED  finance_query::backtesting::strategy::SmaCrossover (signature)
CHANGED  finance_query::backtesting::strategy::Strategy (body)
CHANGED  finance_query::backtesting::strategy::StrategyContext (signature)
CHANGED  finance_query::backtesting::strategy::ensemble::EnsembleMode (body)
CHANGED  finance_query::backtesting::strategy::ensemble::EnsembleStrategy::add (signature)
CHANGED  finance_query::backtesting::strategy::prebuilt::BollingerMeanReversion (signature)
CHANGED  finance_query::backtesting::strategy::prebuilt::DonchianBreakout (signature)
CHANGED  finance_query::backtesting::strategy::prebuilt::MacdSignal (signature)
CHANGED  finance_query::backtesting::strategy::prebuilt::RsiReversal (signature)
CHANGED  finance_query::backtesting::strategy::prebuilt::SmaCrossover (signature)
CHANGED  finance_query::backtesting::walk_forward::WalkForwardConfig (signature)
CHANGED  finance_query::backtesting::walk_forward::WalkForwardConfig::run (signature)
CHANGED  finance_query::backtesting::walk_forward::WalkForwardReport (body)
CHANGED  finance_query::backtesting::walk_forward::WindowResult (signature)
CHANGED  finance_query::cftc::commitments_of_traders (signature)
CHANGED  finance_query::domains::Commodity (body)
CHANGED  finance_query::domains::CryptoCoin (body)
CHANGED  finance_query::domains::Discovery (body)
CHANGED  finance_query::domains::EconomicIndicator (body)
CHANGED  finance_query::domains::Filings (body)
CHANGED  finance_query::domains::ForexPair (body)
CHANGED  finance_query::domains::FuturesContract (body)
CHANGED  finance_query::domains::Index (body)
CHANGED  finance_query::domains::MarketCalendar (body)
CHANGED  finance_query::domains::Snapshot (body)
CHANGED  finance_query::domains::commodities::Commodity (body)
CHANGED  finance_query::domains::commodities::Commodity::quote (body)
CHANGED  finance_query::domains::crypto::CryptoCoin (body)
CHANGED  finance_query::domains::discovery::Discovery (body)
CHANGED  finance_query::domains::economic::EconomicIndicator (body)
CHANGED  finance_query::domains::filings::Filings (body)
CHANGED  finance_query::domains::filings::Filings::search_all (signature)
CHANGED  finance_query::domains::forex::ForexPair (body)
CHANGED  finance_query::domains::futures::FuturesContract (body)
CHANGED  finance_query::domains::indices::Index (body)
CHANGED  finance_query::domains::market::Market::grouped_daily (signature)
CHANGED  finance_query::domains::market::MarketCalendar (body)
CHANGED  finance_query::domains::snapshot::Snapshot (body)
CHANGED  finance_query::edgar::archive (body)
CHANGED  finance_query::edgar::company_facts (body)
CHANGED  finance_query::edgar::filing_index (body)
CHANGED  finance_query::edgar::init (body)
CHANGED  finance_query::edgar::resolve_cik (body)
CHANGED  finance_query::edgar::search (signature)
CHANGED  finance_query::edgar::submissions (body)
CHANGED  finance_query::error::ErrorCategory (signature)
CHANGED  finance_query::error::FinanceError (signature)
CHANGED  finance_query::feeds::FeedEntry (signature)
CHANGED  finance_query::feeds::FeedSource (body)
CHANGED  finance_query::feeds::FeedSource::url (body)
CHANGED  finance_query::feeds::fetch_all (body)
CHANGED  finance_query::finance::currencies (body)
CHANGED  finance_query::finance::custom_screener (signature)
CHANGED  finance_query::finance::exchanges (body)
CHANGED  finance_query::finance::fear_and_greed (body)
CHANGED  finance_query::finance::fear_and_greed_crypto (body)
CHANGED  finance_query::finance::hours (body)
CHANGED  finance_query::finance::indices (signature)
CHANGED  finance_query::finance::industry (signature)
CHANGED  finance_query::finance::lookup (body)
CHANGED  finance_query::finance::market_summary (body)
CHANGED  finance_query::finance::news (body)
CHANGED  finance_query::finance::screener (signature)
CHANGED  finance_query::finance::search (body)
CHANGED  finance_query::finance::sector (body)
CHANGED  finance_query::finance::trending (body)
CHANGED  finance_query::fmp::init (body)
CHANGED  finance_query::fred::TreasuryYield (signature)
CHANGED  finance_query::fred::init (body)
CHANGED  finance_query::gdelt::news (body)
CHANGED  finance_query::indicators::AroonData (signature)
CHANGED  finance_query::indicators::AroonResult (signature)
CHANGED  finance_query::indicators::CandlePattern (body)
CHANGED  finance_query::indicators::ElderRayResult (signature)
CHANGED  finance_query::indicators::IchimokuData (body)
CHANGED  finance_query::indicators::IchimokuResult (body)
CHANGED  finance_query::indicators::Indicator (signature)
CHANGED  finance_query::indicators::IndicatorError (signature)
CHANGED  finance_query::indicators::IndicatorResult (signature)
CHANGED  finance_query::indicators::IndicatorsSummary (signature)
CHANGED  finance_query::indicators::MacdData (signature)
CHANGED  finance_query::indicators::MacdResult (signature)
CHANGED  finance_query::indicators::StochasticData (body)
CHANGED  finance_query::indicators::StochasticResult (body)
CHANGED  finance_query::indicators::accumulation_distribution (body)
CHANGED  finance_query::indicators::accumulation_distribution::accumulation_distribution (body)
CHANGED  finance_query::indicators::adx (body)
CHANGED  finance_query::indicators::adx::adx (body)
CHANGED  finance_query::indicators::alma (body)
CHANGED  finance_query::indicators::alma::alma (body)
CHANGED  finance_query::indicators::aroon (body)
CHANGED  finance_query::indicators::aroon::AroonResult (signature)
CHANGED  finance_query::indicators::aroon::aroon (body)
CHANGED  finance_query::indicators::awesome_oscillator (body)
CHANGED  finance_query::indicators::awesome_oscillator::awesome_oscillator (body)
CHANGED  finance_query::indicators::balance_of_power (body)
CHANGED  finance_query::indicators::balance_of_power::balance_of_power (body)
CHANGED  finance_query::indicators::bollinger::bollinger_bands (signature)
CHANGED  finance_query::indicators::bollinger_bands (signature)
CHANGED  finance_query::indicators::cci (body)
CHANGED  finance_query::indicators::cci::cci (body)
CHANGED  finance_query::indicators::chaikin_oscillator (body)
CHANGED  finance_query::indicators::chaikin_oscillator::chaikin_oscillator (body)
CHANGED  finance_query::indicators::choppiness_index (body)
CHANGED  finance_query::indicators::choppiness_index::choppiness_index (body)
CHANGED  finance_query::indicators::cmf (body)
CHANGED  finance_query::indicators::cmf::cmf (body)
CHANGED  finance_query::indicators::cmo (body)
CHANGED  finance_query::indicators::cmo::cmo (body)
CHANGED  finance_query::indicators::coppock_curve (body)
CHANGED  finance_query::indicators::coppock_curve::coppock_curve (body)
CHANGED  finance_query::indicators::dema (body)
CHANGED  finance_query::indicators::dema::dema (body)
CHANGED  finance_query::indicators::donchian_channels (body)
CHANGED  finance_query::indicators::donchian_channels::donchian_channels (body)
CHANGED  finance_query::indicators::elder_ray (body)
CHANGED  finance_query::indicators::elder_ray::elder_ray (body)
CHANGED  finance_query::indicators::ema (signature)
CHANGED  finance_query::indicators::ema::ema (signature)
CHANGED  finance_query::indicators::fibonacci_retracement (body)
CHANGED  finance_query::indicators::fibonacci_retracement::fibonacci_retracement (body)
CHANGED  finance_query::indicators::heikin_ashi (body)
CHANGED  finance_query::indicators::heikin_ashi::heikin_ashi (body)
CHANGED  finance_query::indicators::hma (body)
CHANGED  finance_query::indicators::hma::hma (body)
CHANGED  finance_query::indicators::ichimoku (signature)
CHANGED  finance_query::indicators::ichimoku::IchimokuResult (body)
CHANGED  finance_query::indicators::ichimoku::ichimoku (signature)
CHANGED  finance_query::indicators::keltner_channels (body)
CHANGED  finance_query::indicators::keltner_channels::keltner_channels (body)
CHANGED  finance_query::indicators::macd (signature)
CHANGED  finance_query::indicators::macd::MacdResult (signature)
CHANGED  finance_query::indicators::macd::macd (signature)
CHANGED  finance_query::indicators::mcginley_dynamic (body)
CHANGED  finance_query::indicators::mcginley_dynamic::mcginley_dynamic (body)
CHANGED  finance_query::indicators::mfi (body)
CHANGED  finance_query::indicators::mfi::mfi (body)
CHANGED  finance_query::indicators::momentum (body)
CHANGED  finance_query::indicators::momentum::momentum (body)
CHANGED  finance_query::indicators::obv (body)
CHANGED  finance_query::indicators::obv::obv (body)
CHANGED  finance_query::indicators::parabolic_sar (signature)
CHANGED  finance_query::indicators::parabolic_sar::parabolic_sar (signature)
CHANGED  finance_query::indicators::patterns::CandlePattern (body)
CHANGED  finance_query::indicators::roc (body)
CHANGED  finance_query::indicators::roc::roc (body)
CHANGED  finance_query::indicators::sma (signature)
CHANGED  finance_query::indicators::sma::sma (signature)
CHANGED  finance_query::indicators::stochastic (body)
CHANGED  finance_query::indicators::stochastic::StochasticResult (body)
CHANGED  finance_query::indicators::stochastic::stochastic (body)
CHANGED  finance_query::indicators::stochastic_rsi (body)
CHANGED  finance_query::indicators::stochastic_rsi::stochastic_rsi (body)
CHANGED  finance_query::indicators::summary::AroonData (signature)
CHANGED  finance_query::indicators::summary::IchimokuData (body)
CHANGED  finance_query::indicators::summary::IndicatorsSummary (signature)
CHANGED  finance_query::indicators::summary::MacdData (signature)
CHANGED  finance_query::indicators::summary::StochasticData (body)
CHANGED  finance_query::indicators::supertrend (signature)
CHANGED  finance_query::indicators::supertrend::supertrend (signature)
CHANGED  finance_query::indicators::tema (body)
CHANGED  finance_query::indicators::tema::tema (body)
CHANGED  finance_query::indicators::true_range (body)
CHANGED  finance_query::indicators::true_range::true_range (body)
CHANGED  finance_query::indicators::vwap (body)
CHANGED  finance_query::indicators::vwap::vwap (body)
CHANGED  finance_query::indicators::vwma (body)
CHANGED  finance_query::indicators::vwma::vwma (body)
CHANGED  finance_query::indicators::williams_r (body)
CHANGED  finance_query::indicators::williams_r::williams_r (body)
CHANGED  finance_query::indicators::wma (body)
CHANGED  finance_query::indicators::wma::wma (body)
CHANGED  finance_query::indicators::zigzag (signature)
CHANGED  finance_query::indicators::zigzag::zigzag (signature)
CHANGED  finance_query::openfigi::SecurityIdKind (body)
CHANGED  finance_query::openfigi::SecurityMapping (body)
CHANGED  finance_query::openfigi::resolve (body)
CHANGED  finance_query::openfigi::resolve_cusip (body)
CHANGED  finance_query::openfigi::resolve_isin (body)
CHANGED  finance_query::openfigi::resolve_many (signature)
CHANGED  finance_query::openfigi::resolve_many_with (body)
CHANGED  finance_query::openfigi::resolve_sedol (body)
CHANGED  finance_query::providers::config::Providers (body)
CHANGED  finance_query::quote::AssetProfile (signature)
CHANGED  finance_query::quote::CalendarEvents (body)
CHANGED  finance_query::quote::DefaultKeyStatistics (signature)
CHANGED  finance_query::quote::Earnings (body)
CHANGED  finance_query::quote::EquityPerformance (body)
CHANGED  finance_query::quote::FinancialData (signature)
CHANGED  finance_query::quote::FundPerformance (body)
CHANGED  finance_query::quote::FundProfile (body)
CHANGED  finance_query::quote::IndexTrend (body)
CHANGED  finance_query::quote::IndustryTrend (body)
CHANGED  finance_query::quote::MajorHoldersBreakdown (body)
CHANGED  finance_query::quote::NetSharePurchaseActivity (body)
CHANGED  finance_query::quote::Price (signature)
CHANGED  finance_query::quote::QuoteTypeData (signature)
CHANGED  finance_query::quote::SectorTrend (body)
CHANGED  finance_query::quote::SummaryDetail (signature)
CHANGED  finance_query::quote::SummaryProfile (signature)
CHANGED  finance_query::quote::TopHoldings (signature)
CHANGED  finance_query::risk::RiskSummary (signature)
CHANGED  finance_query::risk::calmar_ratio (body)
CHANGED  finance_query::risk::cvar::historical_cvar (body)
CHANGED  finance_query::risk::cvar::parametric_cvar (body)
CHANGED  finance_query::risk::drawdown::max_drawdown (body)
CHANGED  finance_query::risk::historical_cvar (body)
CHANGED  finance_query::risk::historical_var (body)
CHANGED  finance_query::risk::information_ratio (body)
CHANGED  finance_query::risk::kelly_criterion (signature)
CHANGED  finance_query::risk::max_drawdown (body)
CHANGED  finance_query::risk::omega_ratio (signature)
CHANGED  finance_query::risk::parametric_cvar (body)
CHANGED  finance_query::risk::parametric_var (body)
CHANGED  finance_query::risk::ratios::calmar_ratio (body)
CHANGED  finance_query::risk::ratios::information_ratio (body)
CHANGED  finance_query::risk::ratios::kelly_criterion (signature)
CHANGED  finance_query::risk::ratios::omega_ratio (signature)
CHANGED  finance_query::risk::ratios::sharpe_ratio (body)
CHANGED  finance_query::risk::ratios::sortino_ratio (body)
CHANGED  finance_query::risk::ratios::tracking_error (body)
CHANGED  finance_query::risk::ratios::win_loss_stats (signature)
CHANGED  finance_query::risk::sharpe_ratio (body)
CHANGED  finance_query::risk::sortino_ratio (body)
CHANGED  finance_query::risk::tracking_error (body)
CHANGED  finance_query::risk::var::historical_var (body)
CHANGED  finance_query::risk::var::parametric_var (body)
CHANGED  finance_query::risk::win_loss_stats (signature)
CHANGED  finance_query::streaming::AlertCondition (signature)
CHANGED  finance_query::streaming::AlertEvaluator (body)
CHANGED  finance_query::streaming::AlertEvent (signature)
CHANGED  finance_query::streaming::AlertExt (signature)
CHANGED  finance_query::streaming::AlertRule (body)
CHANGED  finance_query::streaming::Batched (body)
CHANGED  finance_query::streaming::DepthStream (body)
CHANGED  finance_query::streaming::EconomicStream (body)
CHANGED  finance_query::streaming::MarketHoursType (body)
CHANGED  finance_query::streaming::OptionContractUpdate (signature)
CHANGED  finance_query::streaming::OptionsChainStream (body)
CHANGED  finance_query::streaming::OrderBookUpdate (signature)
CHANGED  finance_query::streaming::PriceSource (signature)
CHANGED  finance_query::streaming::PriceUpdate (signature)
CHANGED  finance_query::streaming::SeriesUpdate (signature)
CHANGED  finance_query::streaming::StreamBatchExt (signature)
CHANGED  finance_query::streaming::TradeStream (body)
CHANGED  finance_query::streaming::TradeTick (signature)
CHANGED  finance_query::streaming::alerts::AlertCondition (signature)
CHANGED  finance_query::streaming::alerts::AlertEvaluator (body)
CHANGED  finance_query::streaming::alerts::AlertEvent (signature)
CHANGED  finance_query::streaming::alerts::AlertExt (signature)
CHANGED  finance_query::streaming::alerts::AlertRule (body)
CHANGED  finance_query::streaming::batch::Batched (body)
CHANGED  finance_query::streaming::batch::StreamBatchExt (signature)
CHANGED  finance_query::streaming::book::OrderBookUpdate (signature)
CHANGED  finance_query::streaming::economic::EconomicStream (body)
CHANGED  finance_query::streaming::economic::SeriesUpdate (signature)
CHANGED  finance_query::streaming::options::OptionContractUpdate (signature)
CHANGED  finance_query::streaming::trades::TradeTick (signature)
CHANGED  finance_query::ticker::core::Ticker (body)
CHANGED  finance_query::ticker::core::Ticker::client_handle (signature)
CHANGED  finance_query::ticker::core::TickerBuilder (body)
CHANGED  finance_query::ticker::core::TickerBuilder::build (body)
CHANGED  finance_query::tickers::core::BatchCapitalGainsResponse (signature)
CHANGED  finance_query::tickers::core::BatchChartsResponse (signature)
CHANGED  finance_query::tickers::core::BatchDividendsResponse (signature)
CHANGED  finance_query::tickers::core::BatchFinancialsResponse (signature)
CHANGED  finance_query::tickers::core::BatchIndicatorsResponse (signature)
CHANGED  finance_query::tickers::core::BatchNewsResponse (signature)
CHANGED  finance_query::tickers::core::BatchOptionsResponse (signature)
CHANGED  finance_query::tickers::core::BatchRecommendationsResponse (signature)
CHANGED  finance_query::tickers::core::BatchSparksResponse (signature)
CHANGED  finance_query::tickers::core::BatchSplitsResponse (signature)
CHANGED  finance_query::tickers::core::Tickers (body)
CHANGED  finance_query::tickers::core::Tickers::charts (body)
CHANGED  finance_query::tickers::core::Tickers::client_handle (signature)
CHANGED  finance_query::tickers::core::TickersBuilder (body)
CHANGED  finance_query::translation::translate_texts (body)
```


## [3.4.0] - 2026-11-18

<!-- soothfast:notes -->
### 📖 Overview

RSI now uses Wilder's smoothing, the one its definition specifies, so `rsi`,
`stochastic_rsi` and every RSI condition in a backtest match TA-Lib and
TradingView. Change-percent fields are in percent everywhere: the Yahoo
sources that sent fractions are scaled where they enter the library. Batch
quotes carry every field Yahoo's batch endpoint sends instead of a handful,
search results keep their company names, the split calendar stops repeating
rows, and calendar dividend amounts and option contract counts are filled in.
Errors say what went wrong: an unknown symbol is named, and a request Yahoo
rejects is reported as an invalid parameter. `quinn-udp` moves past a
RUSTSEC advisory.

### ⬆️ Upgrade notes

- RSI values change. The smoothing weight is `1 / period` instead of
  `2 / (period + 1)`, so the same period reacts about half as fast and
  crosses the 30 and 70 levels less often. This reaches `rsi`,
  `stochastic_rsi`, `Chart::rsi`, the RSI fields of `IndicatorsSummary` and
  RSI conditions in backtests. A strategy tuned on 3.3 numbers needs
  retuning; the old `rsi(14)` is close to the new `rsi(7)` or `rsi(8)`.
- Stop multiplying change-percent values by 100. `Quote`'s
  `regular_market_change_percent`, `pre_market_change_percent` and
  `post_market_change_percent`, and the change fields of `SectorData` and
  `IndustryData`, are now percent (`0.39`) instead of a fraction (`0.0039`).
  No type changed.
- `FinanceError` gains `NoProviderSupports`. The enum is `#[non_exhaustive]`,
  so a `match` already needs a wildcard arm. A 400 from Yahoo is now
  `FinanceError::InvalidParameter` instead of `UnexpectedResponse`.
- Batch quotes come back in the order the symbols were requested instead of
  sorted by symbol.
- FINRA short-volume counts are whole shares. Rows since 2026-02-23 carried
  fractions.
<!-- /soothfast:notes -->

### ✨ Features

- List fq-mcp on the MCP Registry (#626)
- Annotate MCP tools with titles and hints (#627)

### 🐛 Fixes

- Use Wilder smoothing in RSI (#644). Thanks to @Mattbusel for the fix and
  the TA-Lib reference test.
- Empty, duplicated and mis-statused responses (#628)
- Load the server env file in the MCP service (#637)
- Populate batch quote fields (#635)
- Report change percent in percent everywhere (#634)
- Name the symbol, use accurate statuses (#633)
- Honour vs_currency and screener fields (#632)
- Whole share counts in short volume (#631)
- Rate limit per client behind a proxy (#630)
- Return JSON for request validation errors (#629)
- Stop ignoring the tracked trend file (#616)
- Simplify the retry example for the new clippy lint (#614)
- Populate null calendar and risk probe fields (#607)
- Skip caching batch responses with errors (#606)
- Screener fields, Yahoo 400s, batch errors (#594)

### ⚡ Performance

- Compress JSON responses at the Caddy edge (#596)

### 📦 Dependencies

- Bump soothfast to 0.6.0 (#669)
- Bump debian from `7c7b2c9` to `734a72b` in /server (#640)
- Bump quinn-udp to 0.5.16 (#642)
- Bump debian from `7c7b2c9` to `734a72b` in /finance-query-mcp (#639)
- Bump the all-dependencies group with 3 updates (#638)
- Bump zip to 9.2.2 and redis to 1.8.1 (#602)
- Bump fuzz and v1 lockfiles for advisories (#603)
- Bump rmcp to 3.9 (#608)
- Bump soothfast to 0.5.6 (#600)

### 🔧 Internal

- Publish docs and trend from the soothfast run (#674)
- Stop gating captured doc output on PRs (#670)
- Drop llms.txt and its generation (#667)
- Bump the soothfast workflow pin (#624)
- Bump the soothfast workflow pin (#619)
- Replace the hand-written soothfast workflow (#613)
- Repin rust-toolchain and setup-mold SHAs (#604)
- Give the deploy config check its inputs (#598)
- Validate the Caddyfile and compose files (#597)
- Probe calendar and backtest routes (#595)

### 🔒 Security

- Bumped `quinn-udp` 0.5.15 → 0.5.16 in `Cargo.lock` (RUSTSEC-2026-0538: a
  receive loop that can spin after a truncated datagram) (#642). `reqwest`
  pulls it in through `quinn`.
- Accepted RUSTSEC-2026-0543 (`chrono`) and RUSTSEC-2026-0555 (`chrono-tz`)
  in `deny.toml` (#668). Both mark the crates unmaintained, report no
  vulnerability and have no fixed release.
- Bumped the packages named by open Dependabot alerts in the `fuzz/` and
  `v1/` lockfiles (#603). Neither is part of the published crate.

---

### 🔍 API surface

```
CHANGED  finance_query::EventKind (body)
CHANGED  finance_query::FinanceError (signature)
CHANGED  finance_query::FormattedValue (body)
CHANGED  finance_query::Quote (body)
CHANGED  finance_query::SearchQuote (body)
CHANGED  finance_query::error::FinanceError (signature)
CHANGED  finance_query::models::calendar::EventKind (body)
CHANGED  finance_query::models::discovery::search::quote::SearchQuote (body)
CHANGED  finance_query::models::market::industries::response::BenchmarkPerformance (body)
CHANGED  finance_query::models::market::industries::response::IndustryCompany (body)
CHANGED  finance_query::models::market::industries::response::IndustryPerformance (body)
CHANGED  finance_query::models::market::sectors::response::SectorCompany (body)
CHANGED  finance_query::models::market::sectors::response::SectorIndustry (body)
CHANGED  finance_query::models::market::sectors::response::SectorPerformance (body)
CHANGED  finance_query::models::quote::data::Quote (body)
CHANGED  finance_query::models::quote::formatted_value::FormattedValue (body)
CHANGED  finance_query::models::quote::price::Price (body)
CHANGED  finance_query::quote::Price (body)
CHANGED  finance_query::ticker::core::Ticker::asset_profile (body)
CHANGED  finance_query::ticker::core::Ticker::calendar (body)
```

### 📊 Gate movement

| item | metric | was | now | delta |
|---|---|---:|---:|---:|
| `finance_query::bt_strategy_builder` | allocs | 328.0 | 301.0 | -8.2% |
| `finance_query::ref_bench_tema` | instructions | 5308185.0 | 5029830.0 | -5.2% |


## [3.3.1] - 2026-11-07

<!-- soothfast:notes -->
### 📖 Overview

Building a `Ticker`, `Tickers` or `Providers` no longer talks to Yahoo. The
cookie and crumb handshake now happens on the first request that needs it and
is shared from there, so constructing a handle works offline and costs nothing
when nothing is fetched. Yahoo's real-time WebSocket stream verifies TLS
against the operating system's certificate store, the one HTTP requests
already used, and `rustls-webpki` moves past the emSign distrust advisory.

### ⬆️ Upgrade notes

- A bad proxy setting or a failed Yahoo handshake now surfaces as an error
  from the first fetch instead of from `build()`. Code that relied on
  `build()` failing fast should handle it on first use.
- `PriceStream` needs CA certificates installed on the host, as HTTP requests
  already did. A host without them now fails the WebSocket connection the
  same way it fails HTTPS.
<!-- /soothfast:notes -->

### 🐛 Fixes

- Pin search display names as intermittent (#590)
- Pin keyed-only and intermittent probe fields (#584)

### ⚡ Performance

- Defer Yahoo auth until the first request (#563)
- Cut local build and test cost (#561)

### 📦 Dependencies

- Bump quinn-proto to 0.11.19 (#587)
- Bump soothfast to 0.5.5, skip GDELT 429s (#585)
- Bump soothfast to 0.5.4, turn on labels (#583)
- Bump the all-dependencies group with 4 updates (#582)
- Bump soothfast to 0.5.2, prebuild the spec jobs (#574)
- Bump certifi and virtualenv in v1 (#566)
- Bump tokio, schemars, serde_json and uuid (#567)

### 🔧 Internal

- Skip bot runs by author, not actor (#588)
- Bump actions/upload-artifact from 7.0.1 to 7.0.2 (#581)
- Bump Swatinem/rust-cache from 2.9.2 to 2.9.3 (#580)
- Bump zizmorcore/zizmor-action from 0.6.1 to 0.8.0 (#579)
- Bump appleboy/ssh-action from 1.2.4 to 1.2.5 (#578)
- Bump github/codeql-action/upload-sarif from 4.36.0 to 4.39.1 (#577)
- Drop unused tower-http compression-full (#571)
- Cache soothfast item store with the runs (#565)
- Run unit tests through soothfast test (#568)

### 🔒 Security

- Bumped `rustls-webpki` 0.103.15 → 0.103.16 (RUSTSEC-2026-0382, the emSign
  intermediate distrust) (#562). `rustls-webpki` verifies every HTTPS and
  WebSocket connection the library makes.
- Removed `webpki-roots` from the dependency tree (RUSTSEC-2026-0381) by
  switching `tokio-tungstenite` to the OS trust store (#562).
- Bumped `quinn-proto` 0.11.17 → 0.11.19 in `Cargo.lock` (RUSTSEC-2026-0338,
  RUSTSEC-2026-0340, RUSTSEC-2026-0343: panics in the QUIC state machine)
  (#587). It is only reachable through `reqwest`'s `http3` feature, which is
  off, so no build compiled it.

---

### 🔍 API surface

```
CHANGED  finance_query::ClientHandle (signature)
CHANGED  finance_query::providers::provider::Provider::capabilities (body)
CHANGED  finance_query::ticker::core::ClientHandle (signature)
CHANGED  finance_query::ticker::core::Ticker::client_handle (body)
CHANGED  finance_query::ticker::core::Ticker::quote (body)
CHANGED  finance_query::ticker::core::TickerBuilder::build (body)
CHANGED  finance_query::tickers::core::Tickers::client_handle (body)
```

### 📊 Gate movement

| item | metric | was | now | delta |
|---|---|---:|---:|---:|
| `finance_query::capability_name` | instructions | 23.0 | 26.0 | +13.0% |
| `finance_query::cond_bench_in_loss` | instructions | 4054904.0 | 4323979.0 | +6.6% |
| `finance_query::ind_last_value` | instructions | 20.0 | 23.0 | +15.0% |
| `finance_query::ref_bench_awesome_oscillator` | instructions | 3419993.0 | 3217522.0 | -5.9% |
| `finance_query::ref_bench_htf_region` | instructions | 6111957.0 | 6423835.0 | +5.1% |
| `finance_query::ref_bench_macd` | instructions | 3392868.0 | 3222938.0 | -5.0% |
| `finance_query::ref_bench_typical_price` | instructions | 5350300.0 | 5647829.0 | +5.6% |


## [3.3.0] - 2026-10-19

<!-- soothfast:notes -->
### 📖 Overview

Protocol TVL no longer downloads a protocol's entire history to report its
current value. `CryptoCoin::tvl` reads DefiLlama's shared protocol list instead
of the per-protocol payload (10.8 MB for Aave), so it stops running into the
45-second timeout, and grouped protocols such as Aave or Spark are summed from
their sub-protocols the way DefiLlama itself reports them. Market-calendar
earnings entries carry the rest of what Nasdaq publishes: company name,
estimate count, EPS surprise, last year's EPS and report date, and market cap.
`rustls` and `zip` move past seven RUSTSEC advisories.

### ⬆️ Upgrade notes

- `CalendarDetail::Earnings` gains six fields and is now `#[non_exhaustive]`.
  A pattern that names every field without `..`, or code that builds the
  variant directly, stops compiling. Add `..` to the pattern.
- Negative EPS figures from the Nasdaq earnings calendar now come back
  negative. Accounting-style `($0.12)` used to parse as `+0.12`.
- `CryptoCoin::tvl` figures for grouped protocols change. A group leaves out
  the share a sub-protocol excludes from its parent (Spark reads 6.85B,
  matching DefiLlama, instead of 9.50B), and its 1-day and 7-day change only
  compares sub-protocols that report both values.
<!-- /soothfast:notes -->

### ✨ Features

- Carry full earnings data in the market calendar (#546)

### 🐛 Fixes

- Serve protocol TVL from DefiLlama's lite list (#552)

### 📦 Dependencies

- Bump the all-dependencies group across 1 directory with 6 updates (#547)
- Bump virtualenv from 20.36.1 to 21.7.13 in /v1 in the uv group across 1 directory (#543)
- Bump debian from `3783cc0` to `7c7b2c9` in /server (#549)
- Bump debian from `3783cc0` to `7c7b2c9` in /finance-query-mcp (#548)

### 🔧 Internal

- Run CI and security checks on Dependabot PRs (#550)

### 🔒 Security

- Bumped `rustls` 0.23.45 → 0.23.46 (RUSTSEC-2026-0346: `Debug` output of
  client session values exposed TLS secrets; RUSTSEC-2026-0347: buffered
  application data sent to the outer server after ECH rejection;
  RUSTSEC-2026-0348: Brotli certificate decompression could allocate 1 GiB
  before authentication; RUSTSEC-2026-0349: an unauthenticated ServerHello
  could downgrade later connections to classical key exchange) (#553).
  `rustls` reaches the library through `reqwest` and `tokio-tungstenite`, so
  every HTTP and streaming connection uses it.
- Bumped the optional `zip` dependency 2.4.2 → 9.0.5 (RUSTSEC-2026-0367,
  RUSTSEC-2026-0368, RUSTSEC-2026-0369: `ZipArchive::extract` preserved
  SUID/SGID bits and created or followed symlinks outside the destination)
  (#553). The library only reads archive entries and never calls `extract`,
  so it was not exposed; the bump clears the advisories for `secftd`,
  `housetrades` and `translation-offline` builds.

---

### 🔍 API surface

```
CHANGED  finance_query::CalendarDetail (signature)
CHANGED  finance_query::models::calendar::market::CalendarDetail (signature)
```


## [3.2.0] - 2026-10-02

<!-- soothfast:notes -->
### 📖 Overview

Bulk stock ingestion arrives. `Discovery::stock_listings_page` and
`Market::stock_bars_page` download a dated stock directory and daily or
intraday bars one page at a time, and resume from a `PageCursor` that is pinned
to the operation, request and provider that issued it, so a continuation can
never silently change providers or queries. Polygon serves both; FMP adds
company profiles with CIK, IPO date, CUSIP, ISIN and ETF/ADR/fund flags, the
actively-trading and full stock directories, resumable delisted-company pages
and bulk profile downloads. `ProvidersBuilder` gains `providers`, `endpoint`
and `requests_per_minute`, so a keyed adapter can be pointed at another host or
given its own rate budget. Three configuration fixes stop a misconfigured
keyed provider from looking like a transport failure.

### ⬆️ Upgrade notes

There are no signature breaks: new model fields are appended, and the new
trait operations default to `NotSupported`. Three behavior changes to check:

- FMP intraday candle timestamps now read FMP's local times as New York time,
  so they shift 4–5 hours later than before.
- Polygon refusals that name the plan or entitlement now return the new
  `FinanceError::NotEntitled` instead of `AuthenticationFailed`. The variant
  is new on a `#[non_exhaustive]` enum, so existing matches keep compiling,
  but code that treated those refusals as a bad key should match it too.
  `AuthenticationFailed` now means the key itself was refused.
- A keyed provider whose environment variable is set but blank now counts as
  unset, so it is not routed. Before, it was routed with no client, which made
  the server panic at startup.
<!-- /soothfast:notes -->

### ✨ Features

- Add resumable stock downloads and FMP profiles (#524)

### 🐛 Fixes

- Fall back to FRED_API_KEY when unconfigured
- Skip retry for non-retriable provider errors
- Require non-blank keyed provider env vars

### 📦 Dependencies

- Bump the uv group across 1 directory with 3 updates (#537)
- Bump rust from `1469a27` to `ff52144` in /finance-query-mcp (#501)
- Bump rust from `1469a27` to `ff52144` in /server (#502)
- Bump debian from `8820086` to `3783cc0` in /finance-query-mcp (#528)
- Bump debian from `8820086` to `3783cc0` in /server (#529)
- Bump the all-dependencies group across 1 directory with 4 updates (#527)
- Bump soothfast to v0.3.4

### 🔧 Internal

- Bump ossf/scorecard-action from 2.4.3 to 2.4.4 (#532)
- Bump actions/checkout from 7.0.0 to 7.0.1 (#533)
- Bump Swatinem/rust-cache from 2.9.1 to 2.9.2 (#534)
- Bump astral-sh/setup-uv from 9.0.0 to 10.2.0 (#535)
- Bump step-security/harden-runner from 2.21.0 to 2.21.1 (#536)
- Measure the soothfast baseline in full
- Record gate references on bot pushes
- Stop PR runs from evicting master caches
- Adopt soothfast 0.3.3 run reuse (#509)
- Speed up PR builds and Docker caching

### 🔒 Security

- Bumped `rustls` 0.23.43 → 0.23.45 (RUSTSEC-2026-0285: TLS 1.3 handshake
  messages incorrectly accepted across encryption level boundaries, medium
  severity). `rustls` reaches the library through `reqwest` and
  `tokio-tungstenite`, so every HTTP and streaming connection uses it.
- Three advisories were cleared in the legacy v1 Python service, which is not
  part of the published crate: urllib3 2.8.0 fixes HTTPS proxy TLS settings
  being ignored (GHSA-8988-9cw3-xx77, high), unbounded chunk-size buffering
  (GHSA-vxq7-64xx-v4gw, high) and a chunked Deflate infinite loop
  (GHSA-gh4c-6fx4-qh6g, medium).

---

### 🔍 API surface

```
ADDED    finance_query::PageCursor
ADDED    finance_query::PriceAdjustment
ADDED    finance_query::ProviderPage
ADDED    finance_query::StockBar
ADDED    finance_query::StockBarsRequest
ADDED    finance_query::StockListing
ADDED    finance_query::StockListingRequest
ADDED    finance_query::StockType
ADDED    finance_query::TickerChange
ADDED    finance_query::adapters::edgar::archive
ADDED    finance_query::adapters::edgar::init_with_rate
ADDED    finance_query::domains::discovery::Discovery::delisted_stocks_page
ADDED    finance_query::edgar::archive
ADDED    finance_query::edgar::init_with_rate
ADDED    finance_query::models::chart::stock_bars::PriceAdjustment
ADDED    finance_query::models::chart::stock_bars::StockBar
ADDED    finance_query::models::chart::stock_bars::StockBarsRequest
ADDED    finance_query::models::chart::stock_bars::StockBarsRequest::with_sort
ADDED    finance_query::models::discovery::figi::MappingFilter
ADDED    finance_query::models::discovery::listings::StockListing
ADDED    finance_query::models::discovery::listings::StockListingRequest
ADDED    finance_query::models::discovery::listings::StockType
ADDED    finance_query::models::discovery::listings::TickerChange
ADDED    finance_query::models::pagination::PageCursor
ADDED    finance_query::models::pagination::PageCursor::continuation
ADDED    finance_query::models::pagination::ProviderPage
ADDED    finance_query::openfigi::MappingFilter
ADDED    finance_query::openfigi::resolve_many_with
ADDED    finance_query::providers::config::ProvidersBuilder::api_key
ADDED    finance_query::providers::config::ProvidersBuilder::endpoint
ADDED    finance_query::providers::config::ProvidersBuilder::requests_per_minute
CHANGED  finance_query::CompanyProfile (signature)
CHANGED  finance_query::FinanceError (signature)
CHANGED  finance_query::Operation (signature)
CHANGED  finance_query::ProvidersBuilder (body)
CHANGED  finance_query::ScreenerFilters (signature)
CHANGED  finance_query::ScreenerMatch (signature)
CHANGED  finance_query::SymbolDetails (signature)
CHANGED  finance_query::SymbolMatch (signature)
CHANGED  finance_query::adapters::edgar::init_with_config (body)
CHANGED  finance_query::crypto::SymbolMatch (signature)
CHANGED  finance_query::edgar::init_with_config (body)
CHANGED  finance_query::error::FinanceError (signature)
CHANGED  finance_query::models::discovery::reference::ScreenerFilters (signature)
CHANGED  finance_query::models::discovery::reference::ScreenerMatch (signature)
CHANGED  finance_query::models::discovery::reference::SymbolDetails (signature)
CHANGED  finance_query::models::discovery::reference::SymbolMatch (signature)
CHANGED  finance_query::models::fundamentals::company_profile::CompanyProfile (signature)
CHANGED  finance_query::providers::adapter::dispatch::ProviderAdapter (body)
CHANGED  finance_query::providers::adapter::equity::ChartProvider (body)
CHANGED  finance_query::providers::adapter::equity::FilingsProvider (body)
CHANGED  finance_query::providers::adapter::markets::DiscoveryProvider (body)
CHANGED  finance_query::providers::config::ProvidersBuilder (body)
CHANGED  finance_query::providers::operation::Operation (signature)
CHANGED  finance_query::providers::operation::Operation::capability (body)
```

### 📊 Gate movement

| item | metric | was | now | delta |
|---|---|---:|---:|---:|
| `finance_query::score_news` | instructions | 899786.0 | 952514.0 | +5.9% |


## [3.1.0] - 2026-09-12

<!-- soothfast:notes -->
### 📖 Overview

A small release on top of 3.0.0's provider wave. Treasury auction results and
the announced auction schedule join the keyless FiscalData surface:
`EconomicCatalog::treasury_auctions()` returns auction records with the
primary-dealer/direct/indirect bidder split, and `upcoming_auctions()` returns
the schedule of auctions not yet held, both off
`Providers::economic_catalog()`. This extends the FiscalData adapter rather
than adding a provider, since the auction datasets sit behind the same query
grammar as the curated series. A round of probe-driven fixes closes the gaps
that let a misconfigured provider look like a transport failure.

### ⬆️ Upgrade notes

Nothing required. There are no breaking changes, and the Treasury types
(`TreasuryAuction`, `UpcomingAuction`, `TreasuryAuctionQuery`) land under the
existing `fiscaldata` feature rather than a new flag.

Two things worth knowing:

- A provider compiled in without credentials now reports
  `FinanceError::ProviderNotConfigured { provider, env_var }`, naming the
  environment variable that supplies them; a missing `FRED_API_KEY` produced a
  generic client error before. The variant is new on a `#[non_exhaustive]`
  enum, so existing matches keep compiling, but code that keyed off the old
  error should move over. It is distinct from `AuthenticationFailed`, which
  means a credential was supplied and refused.
- `upcoming_auctions()` keeps only the rows carrying the newest published
  `record_date`. Treasury appends each week's schedule without retiring the
  last, so reading the dataset straight returns auctions from 2024.
<!-- /soothfast:notes -->

### ✨ Features

- Treasury auction results and upcoming auction schedule (#476)

### 🐛 Fixes

- Install soothfast 0.3.2 in CI
- Root-cause the six non-auction probe failures (#483)
- Close four silent-failure gaps around the nightly probe (#481)

### 📦 Dependencies

- Bump the all-dependencies group with 2 updates (#475)
- Bump debian from `abd67ff` to `8820086` in /server (#461)
- Bump rust from `99e09cb` to `1469a27` in /server (#460)
- Bump rust from `99e09cb` to `1469a27` in /finance-query-mcp (#459)
- Bump debian from `abd67ff` to `8820086` in /finance-query-mcp (#458)
- Bump soothfast to 0.2.0 (#455)

### 🔧 Internal

- Bump mkdocs-material and pymdown-extensions
- Bump soothfast to v0.3.2 (#491)
- Stop gating generated specs and SDKs at PR time (#487)
- Collapse the two bot regeneration commits into one (#486)
- Move onto the soothfast v0.3 bot action (#472)
- Bump docker/setup-buildx-action from 3.12.0 to 4.3.0 (#463)
- Bump docker/login-action from 4.5.1 to 4.6.0 (#464)
- Bump step-security/harden-runner from 2.19.4 to 2.21.0 (#465)
- Bump actions/upload-artifact from 4.6.2 to 7.0.1 (#462)
- Bump taiki-e/install-action from 2.82.3 to 2.86.7 (#466)

### 🔒 Security

- No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
  were fixed in the library or its direct dependencies in this release.
  `flate2` 1.1.9 was replaced with 1.1.10, which switches its backend and
  brings `miniz_oxide` 0.9.1 and the new transitive `zlib-rs` 0.6.7 into the
  graph; `flate2` is optional here, so this reaches only builds that enable
  it.
- Three advisories were cleared in the legacy v1 documentation tooling, which
  is not part of the published crate and ships in nothing the library links:
  a high-severity ReDoS in `pymdown-extensions` (fixed in 11.0.1, taken at
  11.0.2) and two DOM XSS advisories in `mkdocs-material` (fixed in 9.7.7).

---

### 🔍 API surface

```
ADDED    finance_query::TreasuryAuction
ADDED    finance_query::TreasuryAuctionQuery
ADDED    finance_query::UpcomingAuction
ADDED    finance_query::domains::economic::EconomicCatalog::treasury_auctions
ADDED    finance_query::models::economic::auctions::TreasuryAuction
ADDED    finance_query::models::economic::auctions::TreasuryAuctionQuery
ADDED    finance_query::models::economic::auctions::TreasuryAuctionQuery::new
ADDED    finance_query::models::economic::auctions::UpcomingAuction
CHANGED  finance_query::EconomicProvider (body)
CHANGED  finance_query::FinanceError (signature)
CHANGED  finance_query::Operation (signature)
CHANGED  finance_query::error::FinanceError (signature)
CHANGED  finance_query::providers::adapter::markets::EconomicProvider (body)
CHANGED  finance_query::providers::operation::Operation (signature)
CHANGED  finance_query::providers::operation::Operation::capability (body)
```


## [3.0.0] - 2026-08-30

The library opens up: downstream crates can now register their own providers,
implement the sixteen capability traits directly, and route them alongside the
built-ins. A wave of new keyless providers — World Bank, US Treasury
FiscalData, BLS, Frankfurter/ECB, Binance, Kraken, FINRA, OpenFIGI, DefiLlama,
GDELT, CFTC, plus House/Senate congressional trades and SEC fails-to-deliver —
closes the last key-only capabilities, so forex, crypto, short volume, and
filings all work with nothing configured. The backtesting engine gains margin,
leverage, financing costs, position-sizing schemes, and Pareto multi-objective
search, alongside a large batch of correctness fixes. Streaming adds options
chains, trades, order-book depth, and price alerts. `Ticker`/`Tickers` and the
domain handles now cache by default. Includes several breaking API changes —
see the **Breaking** items under Changed.

### Added

- **Custom provider registration** — the Providers API is now an extension
  point. All sixteen capability traits are public and implementable
  (`async_trait` is re-exported so impls can't version-skew), their signature
  types are nameable, and the capability layer — traits, models, domain
  handles — is compiled unconditionally rather than gated behind built-in
  provider features, so `Providers::forex()` exists even when no built-in
  forex provider is compiled in. `ProvidersBuilder::with_adapter` registers a
  downstream adapter under `Provider::Custom(CustomId)`, `Routes::route` names
  it in a route, and `Providers::from_set` wraps a hand-built set. Routing to
  an id nothing registered fails at build with the new
  `ProviderNotRegistered` error rather than `NoProviderAvailable` on first
  call. Custom ids are interned and capped at `u16`; a collision is checked
  against built-ins only.
- **Provider introspection** — `Provider::all()`, `Provider::capabilities()`,
  and `Capability::candidate_providers()` are now public, so code can ask
  what a provider serves or who serves a capability instead of triggering an
  error and reading its hint. `Capability::all()` iterates the single-bit
  constants, and `Capability::NONE`/`union` allow declaring capability sets
  in a `const`. All three answer for built-ins; a custom provider's set
  lives on its adapter.
- **Instance-scoped API keys** — `ProvidersBuilder` can carry keys per
  `Providers` instance instead of only process-global `init` singletons, so
  two instances can hold different keys for one provider, and rotation and
  test isolation work. Resolution order is scoped key, then singleton, then
  environment; rate-limit buckets are per key.
- **Per-capability fetch mode** — `Routes::route_with` and `fetch_mode_for`
  set `Fetch::Sequential`/`Fetch::Parallel` per capability, so `QUOTE` can
  race providers while a quota-limited capability stays sequential.
- **World Bank Open Data** (`worldbank` feature, keyless) — `Provider::WorldBank`
  serves `Capability::ECONOMIC` with roughly 1,600 global development and macro
  indicators across 200+ economies, closing the gap left by FRED's US focus.
  Series are addressed as `"<COUNTRY>/<INDICATOR>"`
  (`providers.economic("USA/NY.GDP.MKTP.CD")`); a bare indicator resolves
  against the world aggregate `WLD`. Annual/quarterly/monthly period labels are
  normalised to the `YYYY-MM-DD` start of the period and observations are
  returned oldest-first, matching every other `ECONOMIC` provider.
- **US Treasury FiscalData** (`fiscaldata` feature, keyless) —
  `Provider::FiscalData` serves `Capability::ECONOMIC` from the Treasury's own
  publishing platform: federal debt (`"DEBT_TO_PENNY"`), average interest rates,
  and Daily Treasury Statement cash balances. Six curated series ids cover the
  common cases; any other dataset is reachable through the passthrough form
  `"<dataset path>:<value column>"`. FiscalData encodes numbers as strings and
  marks missing figures with the literal string `"null"` — both are normalised.
- **BLS** (`bls` feature) — `Provider::Bls` serves `Capability::ECONOMIC` with
  CPI, unemployment, payrolls, wages, and PPI from the primary source, using
  native BLS series ids (`providers.economic("CUUR0000SA0")`). The first
  provider with a **keyless/keyed dual mode**: without `BLS_API_KEY` it uses
  the keyless v1 route (25 queries/day, ~3 years); with a key it uses v2 (500
  queries/day, 20 years, plus catalog series titles). BLS's `"-"`
  unpublished-value marker becomes `None`, and annual-aggregate rows (`M13` /
  `Q05` / `S03`) are dropped so a monthly series stays strictly monthly.
- **Frankfurter / ECB reference rates** (`frankfurter` feature, keyless) —
  `Provider::Frankfurter` serves `Capability::FOREX`, the first keyless route
  for that capability: `providers.forex("USD", "EUR").quote()` now works with
  nothing configured, where previously every forex route needed an API key.
  ECB rates are a daily reference fix, so quotes carry a price and a change
  against the previous *published* day but no bid/ask. A pair of identical
  currencies is answered locally with `1.0` rather than Frankfurter's HTTP 422.
- **Binance public market data** (`binance` feature, keyless) —
  `Provider::Binance` serves `Capability::CRYPTO` (rolling 24-hour quotes) and
  `Capability::CHART` (arbitrary-interval OHLCV), the first keyless source of
  exchange-grade crypto data. Symbols normalise across every spelling the
  library uses (`bitcoin`, `BTC`, `BTC-USD`, `BTCUSDT`); note that Binance
  lists no USD spot markets, so `"usd"` maps to the USDT stablecoin. Windows
  longer than Binance's 1000-candle page cap are walked automatically (up to
  10,000 candles). A geo-block (HTTP 451) is reported as such and names Kraken
  as the alternative.
- **Kraken public market data** (`kraken` feature, keyless) —
  `Provider::Kraken` serves `Capability::CRYPTO` and `Capability::CHART` from
  endpoints that are keyless *and* reachable from the US, unlike Binance. With
  both providers, `CRYPTO` finally has a real `Fetch::Sequential` fallback
  chain. Kraken's own conventions (`XBT` for Bitcoin, `XDG` for Dogecoin, the
  legacy `X`/`Z` pair prefixes) are translated in both directions, so callers
  pass normal tickers. Kraken caps `/OHLC` at ~720 candles ending at the
  present with no way to page further back — deep history needs Binance or a
  keyed provider.
- **FINRA short-sale volume** (`finra` feature, keyless) — `Provider::Finra`
  serves the short-volume slice of `Capability::FUNDAMENTALS`, giving
  `Ticker::short_volume()` a keyless provider reading from the primary source
  rather than requiring Polygon. FINRA reports each symbol once per reporting
  facility per day (Nasdaq / NYSE / OTC); the adapter sums them into one figure
  per date, matching FINRA's own consolidated daily file. A symbol with no
  reportable short volume returns an empty series rather than an error. Free
  for non-commercial use — see the provider docs.
- **OpenFIGI identifier mapping** (`openfigi` feature, keyless) — new
  crate-level `openfigi` module resolving a CUSIP, ISIN, SEDOL, or FIGI to the
  instruments carrying it: `openfigi::resolve_cusip("037833100")`,
  `resolve_isin`, `resolve_sedol`, and a positional batch `resolve_many` that
  chunks to OpenFIGI's 10-per-request limit. New public types
  `SecurityMapping` and `SecurityIdKind`. It sits beside `edgar` and `fred`
  rather than behind the Providers API because resolution is not tied to a
  symbol handle and maps onto no `Capability`. `OPENFIGI_API_KEY` is optional
  and only raises the quota.
- **DefiLlama** (`defi` feature, keyless) — the library's first on-chain data.
  `Provider::DefiLlama` adds `CryptoCoin::tvl()` and `.tvl_history()` under
  `Capability::CRYPTO` (protocol TVL, per-chain split, 1d/7d change, market
  cap), and a new crate-level `defi` module carries the market-wide views:
  `defi::chains()` and `defi::stablecoins()`, both ranked largest-first. New
  public models `ProtocolTvl`, `ChainAllocation`, `TvlPoint`, `ChainTvl`, and
  `StablecoinSupply`. Per-chain allocations exclude DefiLlama's breakdown keys
  (`-borrowed`, `pool2`, `staking`), which describe the same capital and would
  double-count. DefiLlama serves no prices, so `quote()` falls through to
  another routed provider.
- **GDELT DOC 2.0** (`gdelt` feature, keyless) — `Provider::Gdelt` serves the
  news slice of `Capability::CORPORATE` from GDELT's worldwide online news
  index (65 languages, updated roughly every 15 minutes), giving `Ticker::news()`
  a keyless alternative to Yahoo's scraper and Alpha Vantage's 25 req/day
  quota. GDELT has no ticker vocabulary, so the symbol itself (quoted for an
  exact phrase match) is the search term — precision over recall. GDELT
  rejects phrases under 5 characters, so shorter tickers (`AAPL`, `TSLA`, …)
  error with `InvalidParameter` and dispatch falls through to another
  CORPORATE provider. GDELT has no corporate calendar, so `fetch_events`
  reports `NotSupported`.
- **CFTC Commitments of Traders** (`cftc` feature, keyless) —
  `Provider::Cftc` serves `Capability::FUTURES` with weekly futures
  positioning by trader category (commercial hedgers, swap dealers, managed
  money, other reportables, small traders) via
  `FuturesContract::commitments_of_traders()`, reading the disaggregated
  futures-only combined report from `publicreporting.cftc.gov`. A curated
  table maps common Yahoo-style continuous futures roots (`"GC=F"`, `"CL=F"`,
  …) to their CFTC contract code; anything else is passed through as a raw
  `cftc_contract_market_code`. New public model `CommitmentsOfTraders` /
  `CotObservation`. Covers physical commodities only (agriculture, energy,
  metals) — CFTC reports financial futures separately in the Traders in
  Financial Futures report, which this adapter does not serve; CFTC publishes
  no price quotes at all, so `fetch_futures_quote` reports `NotSupported` and
  falls through to another routed provider (e.g. Polygon).
- **Congressional trades** (`housetrades` / `senatetrades` features, keyless)
  — `Provider::CongressTrades` serves House and Senate Periodic Transaction
  Reports. The House adapter downloads the Clerk's yearly bulk ZIP archives
  and extracts text from born-digital PTR PDFs in-crate (scanned or
  hand-signed filings are skipped — there is no OCR); there is no per-symbol
  query endpoint upstream, so a lookup scans the most recent filings,
  trading completeness for bounded latency. The Senate site renders
  client-side behind bot protection with no query API, so its adapter
  (`senatetrades`) drives the real search flow through headless Chromium.
  With both features compiled in, House and Senate fetch concurrently and
  merge into one result, each row labeled by `office`; if Senate fails — bot
  block, rate limit, network — the merge returns House-only data rather than
  failing the call. New public model `CongressionalTrade`.
- **SEC fails-to-deliver** (`secftd` feature, keyless) — the EDGAR adapter
  now reads the SEC's bi-monthly fails-to-deliver flat files, so
  `Ticker::fails_to_deliver()` works without FMP. `FILINGS` routes
  EDGAR + Yahoo unconditionally instead of only when `FMP_API_KEY` is set.
- **Keyless replacements for keyed-only surfaces** — capabilities that
  previously required FMP, Alpha Vantage, or Polygon now have primary-source
  or derived keyless routes: executive compensation parsed from DEF 14A
  proxy-statement HTML (the Summary Compensation Table, matched by header
  shape since the data is not XBRL-tagged), employee count from EDGAR's
  `dei:EntityNumberOfEmployees` cover-page tag (voluntary — falls back to
  FMP when absent), active listing status from the SEC's bulk ticker files
  (delisted history stays keyed-only), symbol details composed from Yahoo's
  profile modules plus an EDGAR submissions lookup, sector performance
  history derived from the 11 SPDR sector ETFs' daily closes, S&P 500
  constituent changes scraped from Wikipedia's historical-components table,
  and exchange listings served from a local static table of 18 major venues.
  `CALENDAR`, `DISCOVERY`, `INDICES`, `COMMODITIES`, `FUTURES`, and
  `FILINGS` all route through keyless providers by default.
- **Backtesting: margin, leverage, and financing** — `BacktestConfig` gains
  `max_leverage`, margin interest, and a short borrow fee (leverage is free
  without a financing rate, so a debit cash balance accrues margin interest
  alongside the borrow fee), margin-call liquidation, and peak-leverage
  reporting on results. Portfolio backtests accept the same knobs at the
  account level — largest-first maintenance liquidation, pro-rata margin
  interest — instead of rejecting them, and per-trade stop-loss/take-profit
  brackets fire in portfolios through the same shared check as the
  single-symbol engine.
- **Backtesting: position sizing schemes** — configurable sizing
  (`PositionSizing`) replaces all-in entries, applied consistently across
  single-symbol and portfolio engines.
- **Backtesting: Pareto multi-objective search** — optimize across several
  objectives at once and get the non-dominated front back, alongside the
  existing `GridSearch`/`BayesianSearch`/`WalkForward`.
- **New indicators and risk metrics** — Pivot Points, Heikin-Ashi, ZigZag,
  and Fibonacci Retracement join the indicator suite (computation function,
  `Indicator` dispatch, `Chart` extension method, and `IndicatorsSummary`
  field each). CVaR joins `risk::`, and Omega Ratio, Kelly Criterion, Ulcer
  Index, and Information Ratio move from backtest-only metrics to fields on
  the standalone `risk::RiskSummary`, sharing formulas through one
  feature-independent module. Fear & Greed picks up a crypto variant from
  Alternative.me.
- **Streaming: options chains, trades, order-book depth, and price alerts** —
  four new subscribable streams, each a thin handle over the shared
  subscription machinery rather than its own copy.
- **Retry policy and provider health** — opt-in retry with backoff and
  jitter on provider dispatch (`RetryPolicy`), a per-provider health
  snapshot (`ProviderHealth`: success/failure counts, last error,
  rate-limit budget), and exponential reconnect backoff for streaming, all
  sharing one delay implementation.
- Provider-neutral models for company profile, earnings surprises, earnings
  transcripts, and analyst grading history (`CompanyProfile`,
  `EarningsSurprise`, `EarningsTranscript`, grading actions), routed through
  `Ticker` and the filings handle across providers.
- Polygon grouped-daily aggregates and Alpha Vantage market status, wired
  through the public API (both already existed in the adapters, unrouted).
- `FinanceError::NetworkError` for transport failures whose source is withheld.
  Alpha Vantage, FMP, FRED, and Massive all authenticate with a query
  parameter, so all four now use it instead of `HttpError`, whose
  `reqwest::Error` renders the full URL in both `Display` and `Debug` and would
  leak the key into logs. It is retriable.
- `finance_query::alphavantage`, `finance_query::fmp`, and
  `finance_query::polygon` config modules, each exposing `init` and
  `init_with_timeout` alongside the existing `fred::init`. An API key can now
  come from application configuration rather than only from the process
  environment. The adapters' response types stay internal; data still flows
  through `Providers`.
- **CoinGecko trending, global stats, and coin search** are exposed keylessly on
  the server: `GET /v2/crypto/trending`, `GET /v2/crypto/global`, and
  `GET /v2/crypto/search` (plus the `cryptoTrending`/`cryptoGlobal`/`cryptoSearch`
  GraphQL root fields). The library gains matching `crypto::trending()`,
  `crypto::global()`, and `crypto::search()` shortcuts alongside
  `crypto::coins()`/`crypto::coin()`.
- `CalendarKind::MarketStatus` and `MarketCalendar::market_status()` for live
  exchange open/closed status, which Alpha Vantage serves. It was previously
  mapped onto `CalendarKind::MarketHoliday`, so a holiday-calendar query routed
  to Alpha Vantage silently returned live status rows instead.
- `SymbolMatch` gains `id`, `market_cap_rank`, `thumbnail`, and `image`. `id`
  carries a provider-native identifier when it differs from the ticker — the
  CoinGecko coin id, for instance, is what `Providers::crypto` accepts.
- Alpha Vantage gains the `DISCOVERY` capability and ETF coverage:
  `Ticker::etf_profile()` returns a fund's profile and portfolio holdings
  (heaviest first) — no other wired provider serves ETF composition —
  and `providers.discovery()` now routes to Alpha Vantage for `.search(..)`,
  `.exchanges()`, and the new `.listing_status(active)`, which returns the whole
  listed (or delisted) universe. New public models `EtfProfile` and
  `EtfHolding`.
- FRED series discovery and point-in-time data:
  `providers.economic_catalog()` is a new market-wide handle with `.search(query,
  limit)`, `.categories(parent_id)`, and `.releases()`, so a series id no longer
  has to be known up front. `providers.economic("GDPC1").as_of("2020-06-30")`
  returns the series as it was actually published on that date (ALFRED vintage)
  rather than as currently revised — backtesting against revised macro data is
  look-ahead bias. New public models `EconomicSeriesMatch`, `EconomicCategory`,
  and `EconomicRelease`.
- Keyless crypto price history: `Provider::CoinGecko` now serves
  `Capability::CHART`, so `.route(Capability::CHART, [Provider::CoinGecko])`
  makes `providers.crypto("bitcoin").history("usd", range)` work without an API
  key. CoinGecko picks bar granularity from the range (so `interval` is
  advisory) and its OHLC endpoint reports no volume, so those candles carry
  `volume: 0` rather than an interpolated figure.
- Primary-source ownership data from EDGAR, keyless:
  `providers.filings("AAPL").insider_trades(limit)` parses Form 3/4/5 ownership
  XML into typed `InsiderTrade` rows (insider, role, transaction code, shares,
  price, post-transaction holdings, derivative flag), and
  `providers.filings("BRK-B").institutional_holdings()` parses the latest 13F-HR
  information table into `InstitutionalHolding` rows (issuer, CUSIP, value,
  shares, voting authority). XML is read by a small in-crate element reader —
  no new dependency, same reasoning as the RSS/Atom parser.
- Routed EDGAR full-text search: `providers.filings("AAPL").search(query,
  filters)` searches filing *text* within that filer, and `.search_all(..)`
  across every filer, through the `FILINGS` capability. Returns the flattened
  `FilingSearchHit` (with a derived archive URL per hit) rather than EDGAR's raw
  Elasticsearch envelope, which `edgar::search` still exposes unchanged. New
  public models `FilingSearchHit` and `FilingSearchFilters`.
- Cross-market snapshots: `providers.snapshot().get(&["AAPL", "X:BTCUSD",
  "I:SPX"])` answers a mixed watchlist in one request through the `QUOTE` route
  (Polygon's `/v3/snapshot`, max 250 symbols) instead of one request per asset
  class. Unresolvable symbols come back as rows with `error` set rather than
  being dropped. New public models `MarketSnapshot` and `AssetClass`, and a new
  `Snapshot` handle.
- Analyst consensus on `Ticker`: `price_target_consensus()` (high/low/mean/median
  target), `price_target_summary()` (how many targets were published last
  month/quarter/year/all time and their averages), and `rating_consensus()`
  (grade distribution plus a headline label) via the `FUNDAMENTALS` route (FMP).
  These are the provider's own panel-wide rollups, not the raw per-analyst grade
  actions already available through `UpgradeDowngradeHistory`.
- TTM fundamentals snapshots on `Ticker`: `key_metrics_ttm()` and `ratios_ttm()`
  return a single always-current trailing-twelve-month rollup via the
  `FUNDAMENTALS` route (FMP), instead of requiring callers to fetch the latest
  fiscal period and reason about whether it is still current. New public models
  `KeyMetricsTtm` and `FinancialRatiosTtm`.
- Ownership/governance on `Ticker`: `executive_compensation()` and
  `employee_count()` via the `CORPORATE` route, both extracted from the
  company's own SEC filings and returned newest-first. FMP also now serves
  `share_float()` on the `FUNDAMENTALS` route, so it works when FMP is routed
  ahead of Yahoo. New public models `ExecutiveCompensation` and `EmployeeCount`.
- Index constituents: `providers.index("^GSPC").constituents()` and
  `.constituent_changes()` list the current members and membership history of
  the S&P 500, Nasdaq 100, and Dow Jones. Constituents and S&P 500 changes
  have keyless routes (Wikipedia); FMP serves the rest.
  `MajorIndex::from_symbol` maps common symbol spellings.
- Short data on `Ticker`: `short_interest()`, `short_volume()`, and
  `share_float()` via the `FUNDAMENTALS` route. The default Yahoo route
  derives short interest (current + prior-month snapshots) and float from
  key statistics keylessly; FINRA serves daily short volume keyless, and
  Polygon adds the full history.
- Filing text: `providers.filings("AAPL").sections(accession, form)` returns
  the sectioned 10-K/8-K text of a filing and `.risk_factors()` the extracted
  risk factors (EDGAR keyless, Polygon keyed).
- `Ticker::press_releases(limit)` — the company's own releases, distinct from
  press coverage via `news()`.
- `providers.calendar().holidays()` — upcoming market holidays and early
  closes as a new `CalendarKind::MarketHoliday`, served keylessly from a
  local rules table with Polygon as a keyed route.
- `providers.market().sector_performance_history(limit)`, and market
  movers now work on the default keyless route: Yahoo serves
  `gainers()`/`losers()`/`most_active()` derived from its predefined
  screeners, with Alpha Vantage as a second keyed route. `providers.market()`
  and the mover/sector models are available without any provider feature.
- Three market-wide capabilities and handles on the Providers API:
  `Capability::DISCOVERY` with `providers.discovery()` (symbol search,
  reference data, exchanges, screeners), `Capability::CALENDAR` with
  `providers.calendar()` (market-wide earnings/IPO/dividend/split/economic
  calendars), and `Capability::MARKET` with `providers.market()`
  (sector/industry performance and movers).
- Batch quotes for FMP, Polygon, and Alpha Vantage. Routing `QUOTE` to a
  non-Yahoo provider previously fell back to one request per symbol; a
  10-symbol batch now costs one request instead of ten.
- `TickerBuilder::no_cache()`, `TickersBuilder::no_cache()`, and `no_cache()`
  on the domain handles; `.cache_forever()` for the old unbounded-lifetime
  caching.
- `backtesting::PositionExtremes` and `StrategyContext::extremes` — the highest
  and lowest bar high/low/close since the open position was entered. The engine
  folds these once per bar, so `TrailingStop` and `TrailingTakeProfit` read one
  shared running value instead of rescanning the candle history per bar
  (O(bars²) → O(bars)). Both conditions stay `Copy`. Custom conditions can read
  `ctx.extremes`; it is `None` outside the engine's bar loop.
- Automatic crumb refresh: a request that fails authentication re-runs the
  Yahoo handshake once and retries. If the refresh itself fails, the shared
  session is dropped so the next caller builds a fresh one.

### Changed

- **Breaking**: `Ticker`, `Tickers`, and the domain handles now cache
  responses by default with a 60-second TTL (matching the server's own quote
  TTL), deduplicating concurrent identical fetches. Previously caching was
  off unless `.cache(ttl)` was set — contradicting the documentation — and
  `CacheMode`'s default was an unbounded lifetime.
  - Migration: `.no_cache()` restores uncached behavior; `.cache_forever()`
    restores unbounded-lifetime caching.
- **Breaking**: `BacktestEngine::run` and `run_with_dividends` now reject
  candles that are not sorted ascending by timestamp, with the same
  `InvalidParameter` error already used for unsorted dividends. Conditions
  binary-search the candle slice, so an unsorted series previously produced
  a silently wrong entry index. `GridSearch`, `BayesianSearch`, and
  `WalkForward` apply the same check once per series rather than once per
  candidate.
- **Breaking**: a Yahoo HTTP 403 whose body names the crumb now surfaces as
  `AuthenticationFailed` rather than `UnexpectedResponse`, so the shared
  session refreshes instead of failing every later caller on it. A 403 that
  does *not* mention the crumb — a datacenter-IP block or abuse throttle —
  keeps mapping to `UnexpectedResponse`, since no handshake can clear it and
  retrying would cost an extra handshake and a discarded session per blocked
  request.
- **Breaking**: `FinanceError` is now `#[non_exhaustive]`. Downstream `match`
  expressions over it need a wildcard arm; in exchange, later variants are
  additive.
- **Breaking**: `Region`, `IndicesRegion`, `Screener`, `Sector`, and `Fetch`
  are now `#[non_exhaustive]` — these sets grow (new markets, screeners,
  dispatch modes), so later variants become additive rather than
  semver-major. Downstream `match` expressions over them need a wildcard
  arm. The closed-set constants enums (`Interval`, `TimeRange`, `Frequency`,
  `StatementType`, `ValueFormat`) deliberately stay exhaustive.
- **Breaking**: `Provider`'s `Serialize` implementation now emits the
  lowercase provider id (`"yahoo"`) instead of the variant name (`"Yahoo"`),
  matching `as_str`, `Display`, and `from_id_str` — previously the
  documented id was the one form that failed to deserialize.
  `Provider::Custom` serializes but does not round-trip, since `from_id_str`
  knows only built-in ids.
- **Breaking**: `streaming::pricing::OptionTypeProto` is renamed to
  `OptionType`.
- The Polygon adapter now calls `api.massive.com` and
  `wss://socket.massive.com` rather than the `polygon.io` hosts, following
  Polygon.io's rebrand to Massive on 2025-10-30. Existing `POLYGON_API_KEY`
  values and the `polygon` feature flag are unchanged.
- Keyed adapters (Alpha Vantage, BLS, FMP, FRED, OpenFIGI, Massive) resolve
  their API keys lazily at request time instead of eagerly from the
  environment, and FMP moved off its legacy `/api/v3`/`/api/v4` paths to
  `/stable` wherever one is published. Transport errors are sanitized so
  keys and request URLs cannot leak through public error types.
- `Capability` values combining several bits display as `"quote|chart"`
  instead of `"unknown"`; `Capability::name()` keeps its documented
  single-bit contract.
- When no routed provider supports the specific operation, the error now
  names that operation and the providers that could serve it
  (`NotSupported`) instead of the generic capability-level
  `NoProviderAvailable`.
- Yahoo sessions are now shared per tokio runtime and client configuration.
  The `finance::*` functions and `Ticker`/`Tickers` construction reuse one
  authenticated session instead of running a fresh cookie + crumb handshake per
  call, cutting each `finance::*` call from three HTTP requests to one.
- Eight oversized source files were split into directories of focused modules:
  `constants.rs`, `backtesting/refs/computed.rs`, `backtesting/result.rs`,
  `backtesting/engine.rs`, `tickers/core.rs`, and the CLI's
  `dashboard/render.rs`, `backtest/results.rs`, and `backtest/state.rs`. Every
  existing path is preserved by re-export; no public API or behavior change.
- The `fq` CLI moved out of the workspace to
  [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli) (history
  preserved), removing the only source of `backtesting`/`rayon` compilation
  in default-feature workspace builds. The CLI itself is unaffected.
- Doc examples in `docs/library/**.md` are now generated and compiled
  living docs, and the CI performance gate runs on native `perf_event`
  measurement (soothfast) instead of valgrind, so regressions reproduce
  locally.

### Fixed

- **Backtesting sizing and margin** — the engine sizes entries from the last
  bar closed before the fill, not the fill bar itself. Short scale-ins are
  sized off equity at 1x and capped at the leverage ceiling, short proceeds
  are reserved in portfolio sizing, and gross exposure is capped at equity.
  Sleeve leverage is measured against portfolio equity. A levered short now
  gets margin-called at any leverage, an intrabar stop outranks a margin
  call on the same bar, a limit fill measures leverage on its fill bar, and
  a leverage setting that would liquidate its own entry is rejected up
  front.
- **Backtesting orders and accounting** — the engine honors order expiry and
  intrabar timing, charges financing on a position still open at the end of
  the series, keeps reinvested dividends across position scaling, and
  measures peak leverage after dividend adjustments. An open position counts
  in summary metrics, crossover and prebuilt exits share one set of
  semantics, and `total_financing_cost` defaults when decoding results
  serialized by older versions.
- **Backtesting metrics and validation** — break-even trades no longer count
  toward the Kelly win rate, and Kelly's inputs are corrected. Metric edge
  cases (empty or degenerate series) return `None` instead of nonsense.
  Non-finite configs, position-sizing parameters the engine cannot honor,
  and degenerate optimizer parameter ranges are rejected with
  `InvalidParameter`. A volatility window ending on a zero close is skipped,
  and sizing schemes stay inside the risk budget.
- **Indicator causality** — the Ichimoku Chikou span reference is causal
  (no look-ahead), and higher-timeframe conditions are evaluated in base
  index space, fixing off-by-one signal alignment inside HTF strategies.
- Yahoo chart candles now populate `adj_close`; it was parsed correctly and
  then discarded during conversion to the public `Candle` model. Alpha
  Vantage weekly and monthly bars carry it too (daily stays unadjusted —
  the adjusted daily endpoint is premium-only).
- Polygon's index-value websocket event (`ev: "V"`) is parsed; it previously
  fell through to `Unknown` and every index-value update was discarded.
- The Yahoo earnings-calls scraper forces HTTP/1.1: reqwest's default HTTP/2
  negotiation against Yahoo's edge intermittently reset streams with
  `PROTOCOL_ERROR`.
- EDGAR's filing-index URL pointed at the wrong host, Yahoo's sector-PE
  sampling had drifted from the sector list, and the local market-calendar
  provider errored on an empty date range instead of defaulting to upcoming
  holidays.
- Alpha Vantage, FMP, and Massive classified an HTTP 429 or 5xx that carried a
  JSON error body as a non-retriable `InvalidParameter`, because the envelope
  was inspected before the status. The status is now authoritative and the
  envelope only applies to an otherwise-successful response.
- Non-timeout transport failures against Alpha Vantage, FMP, FRED, and Massive
  surfaced as `ApiError` or as an `HttpError` rendering the keyed request URL.
  `ApiError` is not retriable, so callers abandoned the request on a transient
  network blip. All four now use `NetworkError`.
- A provider that quotes the submitted API key back in its error text no longer
  carries it into the resulting `FinanceError`. Alpha Vantage, BLS, FMP, FRED,
  and Massive redact the configured key from any message they forward.
- `Providers::builder()` failed for Alpha Vantage, FMP, FRED, and Massive
  whenever their environment variable was unset, even when the key had already
  been supplied programmatically through `init(key)`. Provider initialisation
  now goes through the same client builder as every query, which reads the
  singleton first and falls back to the environment.
- `init("")` and an environment variable set to an empty string configured a
  provider with a blank key, which then failed at the first request with an
  opaque upstream error. Both are rejected up front.
- Polygon WebSocket authentication was fire-and-forget: an invalid key yielded
  a connected stream that silently never produced an event. The handshake is
  now awaited and a rejection surfaces as `AuthenticationFailed`.
- Polygon `ShareFloat::outstanding_shares` was always `None`; it is recovered
  from the reported float and float percentage.
- `FinanceError::RateLimited` rendered as "Rate limited (retry after Nones)"
  when no retry hint was available, and "Some(30)s" when there was one.
- GDELT's throttle response carries its retry interval in a plain-text body
  rather than a `Retry-After` header; that interval is now parsed into
  `RateLimited::retry_after` and the message logged instead of discarded.
- EDGAR is no longer dropped from the provider set when Alpha Vantage is
  configured. Auto-injection tested `capabilities().contains(FILINGS)`, and
  Alpha Vantage advertises FILINGS only to serve insider transactions — so
  EDGAR, the sole real filings source, was suppressed and every `filings()`
  call failed. Injection is now keyed on provider identity.
- CoinGecko symbol search puts the ticker in `SymbolMatch::symbol` (uppercased),
  matching every other DISCOVERY provider; it previously put the CoinGecko coin
  id there, which broke the provider-neutral contract for consumers searching
  across providers.
- `RetryPolicy` honored an error's `retry_after` hint with no ceiling, so a
  hostile or buggy upstream could park a caller indefinitely. Capped by the
  new `max_retry_after` (default 5 minutes), kept separate from `max_delay`
  so legitimate multi-minute hints are still honored.
- A stream whose session came up and then failed a few seconds in — auth
  rejection, subscription error, idle kill — reset the reconnect counter
  every cycle and retried forever despite `max_reconnect_attempts`. The
  healthy-session threshold is now 60s, independent of the (short) base
  delay it was keyed to.
- A zero base delay produced the maximum delay instead of zero at high
  attempt counts (`0.0 * inf` is NaN, and `f64::min` returns the other
  operand for NaN).
- `finance::hours()` no longer labels every region's market "U.S. markets".
  Yahoo returns correct per-region session times but hardcodes the U.S.
  label; the name (and its occurrence in the status message) is now derived
  from the market id, so `region=JP` reads "Japanese markets".
- `vwma` is computed with rolling sums instead of rescanning the window each
  bar. Results may differ from previous releases in the last few significant
  digits; a window whose volumes span extreme magnitudes is now rebuilt rather
  than returning a value derived from a cancelled-out denominator.
- A batch quote response whose `result` array contains a non-object element now
  fails that batch instead of yielding an all-empty quote for it.

### Security

- No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
  were fixed in the library or its direct dependencies in this release. The
  yanked `chacha20` 0.10.1 was replaced with 0.10.2.
- Keyed-provider error paths no longer leak credentials: the configured API
  key is redacted from forwarded upstream error text, and transport errors
  no longer render the keyed request URL (see Fixed).
## [2.8.0] - 2026-07-10

Domain handles (`ForexPair`, `CryptoCoin`, `Index`, `FuturesContract`,
`Commodity`) gain chart/history, indicators, and risk analytics, moving them
toward parity with `Ticker`. A new financial event calendar aggregates
earnings, dividends, options expirations, and (with `fred`) economic releases
across symbols. The `streaming` module gains `NewsStream`, a polled RSS/Atom
counterpart to `PriceStream`. Several dependencies pulling in outsized
transitive weight (`feed-rs`, `scraper`, `governor`, `indicatif`) were
replaced with small hand-rolled implementations or removed outright. Includes
a handful of breaking API changes — see Changed/Removed below.

### Added

- **`chart()` / `history()` on domain handles** — `ForexPair`, `CryptoCoin`,
  `Index`, `FuturesContract`, and `Commodity` now expose historical OHLCV data,
  bringing them toward parity with `Ticker`. Both route through
  `Capability::CHART` (Yahoo by default) and cache per `(symbol, interval, range)`
  when `.cache(ttl)` is set. `history(range)` is sugar for
  `chart(range.default_interval(), range)`.
  - `CryptoCoin::chart`/`history` take a `vs_currency` and build the chart symbol
    as `"{ID}-{VS}"` (e.g. `"BTC-USD"`), which resolves on the default Yahoo route
    for ticker-style ids; CoinGecko-id coins should route `Capability::CHART` to a
    crypto-aware provider.
- **`TimeRange::default_interval()`** — the per-range default candle interval used
  by `history()` (finer granularity for short ranges, coarser for long ones).
- **`indicators()` / `indicator()` / `risk()` on domain handles** — `ForexPair`,
  `CryptoCoin`, `Index`, `FuturesContract`, and `Commodity` now expose the same
  technical-indicator (`indicators` feature) and risk (`risk` feature) analytics
  as `Ticker`, computed over each handle's cached chart. `CryptoCoin` takes a
  leading `vs_currency` argument on all three (matching its `chart()`).
  - `risk()` annualizes with the handle's asset-class trading calendar — 252 days
    for exchange-traded (index/futures/commodity), ~260 for forex, 365 for crypto
    (24/7) — and intraday intervals scale by session length, so Sharpe/Sortino/
    Calmar are correct across asset classes and intervals. `beta` is always `None`
    on domain handles (no benchmark is fetched).
- **Financial event calendar** — `Ticker::calendar(range)` / `Tickers::calendar(range)`
  → `Vec<CalendarEvent>`, aggregating upcoming earnings, ex-dividend/dividend-payment
  dates, and standard monthly options expirations across one or more symbols into a
  single time-sorted list. With the `fred` feature, `fred::release_dates()` appends a
  curated set of market-moving economic releases (CPI, NFP, GDP, …). New public
  `CalendarEvent` / `EventKind` types.
- `Region::Japan` / `Region::Korea` / `Region::Mexico` / `Region::Qatar` variants
  (verified live against Yahoo's market-time endpoint).
- `ProvidersBuilder::region_code` for parity with `TickerBuilder`/`TickersBuilder`.
- **`NewsStream` / `NewsStreamBuilder`** (`streaming` module) — polls RSS/Atom
  feeds in the background and broadcasts newly discovered entries (deduplicated
  by URL), mirroring the existing `PriceStream` pattern but for pull-only
  sources. `PriceStream` and `NewsStream` now share a generic internal
  `Subscription<T>` broadcast primitive instead of duplicating channel plumbing.
- `feeds::parse_bytes(bytes, source_name)` — parses already-fetched RSS/Atom
  bytes without a network round-trip; used internally by `NewsStream` and
  useful for callers with their own HTTP client/cache/proxy.

### Changed

- Extracted the per-`Indicator` dispatch out of `Ticker::indicator` into a shared
  internal `indicators::compute_indicator(indicator, &chart)`, now reused by both
  `Ticker` and the domain handles (no behavior change). `risk` summaries are now
  computed via an annualization-factor-aware path; `Ticker::risk` is unchanged
  (still the daily 252-period calendar).
- `Tickers::add_symbols`/`remove_symbols`, `PriceStream::subscribe`/`add_symbols`/
  `remove_symbols`, `PriceStreamBuilder::symbols`, `NewsStream::subscribe`/
  `add_sources`/`remove_sources`, `NewsStreamBuilder::sources`, `feeds::fetch_all`,
  `ProvidersBuilder::route`, and `translation::translate_texts` now accept
  `impl IntoIterator<Item = impl Into<String>>` (or `Item = Provider`/`FeedSource`
  where applicable) instead of requiring a `&[...]` slice reference.
- **Breaking**: `finance::hours()` now takes `Option<Region>` instead of
  `Option<&str>`, matching the typed sibling `market_summary`/`trending`/`indices`
  functions.
  - Migration: `finance::hours(Some("JP"))` → `finance::hours(Some(Region::Japan))`
- **Breaking**: `FinanceError::NotSupported`'s `provider`/`operation` fields changed
  from `&'static str` to the typed `Provider`/`Operation` enums, and gained a new
  `candidates: Vec<Provider>` field listing which providers could have served the
  capability. Code matching or destructuring these fields as strings will need
  updating; the `Display` output text is unchanged.
- Internal: the `scraper` crate (html5ever/selectors/cssparser, 56 transitive
  crates) replaced with a minimal hand-rolled HTML element matcher
  (`src/scrapers/html.rs`) behind the Yahoo exchanges/stockanalysis scrapers —
  same approach as the earlier `feed-rs` → hand-rolled RSS parser move. No
  public API change.

### Fixed

- Options chain parsing (`Ticker::options`/`Tickers::options`) now correctly reads
  calls/puts from the per-expiration `options[]` array instead of the top-level
  chain result, which could silently return an empty or incomplete contract list.
- `FinanceError::with_context`/`category`/`is_retriable` now cover `MacroDataError`/
  `FeedParseError`/`ExternalApiError`, which had matching fields but were previously
  silently skipped.

### Removed

- **Breaking**: `Region::cors_domain()` removed (unused, zero call sites anywhere).
- `ClientConfigBuilder`/`ClientConfig::builder()` — dead code, unreachable outside
  the crate and fully superseded by the direct `.timeout()`/`.proxy()`/`.lang()`/
  `.region()`/`.region_code()` setters already on every builder.

### Security

- `feed-rs` (and its `quick-xml`/XML dependency chain) removed entirely; RSS/Atom
  parsing is now a hand-rolled, dependency-free extractor (`src/feeds/parser.rs`),
  resolving RUSTSEC-2026-0195.
- Bumped `crossbeam-epoch` 0.9.18 → 0.9.20 (RUSTSEC-2026-0204).
- Bumped `anyhow` 1.0.102 → 1.0.103 (RUSTSEC-2026-0190, unsoundness in
  `Error::downcast_mut()`).
- Bumped `cxx` 1.0.194 → 1.0.197 (RUSTSEC-2026-0202, unsound), pulled in
  transitively via `ct2rs` under the `translation-offline` feature.

## [2.7.1] - 2026-06-20

Maintenance and internal-architecture release. Domain handles gain opt-in
caching, the spark and streaming paths are routed through the provider
abstraction, and a long-deprecated `Fetch` variant is removed. The default API
surface is otherwise unchanged.

### Added

- **Opt-in per-handle caching for domain handles** (`ForexPair`, `CryptoCoin`,
  `EconomicIndicator`, `Index`, `FuturesContract`, `Commodity`, `Filings`),
  which were previously stateless on every call. New `DomainCache<V>`
  (`src/domains/mod.rs`) is a `String`-keyed, TTL'd response cache with a fetch
  guard that collapses concurrent identical misses. Enable per handle with
  `.cache(ttl)`; default behavior is unchanged (stateless).
- `ProviderAdapter::fetch_spark` trait method (defaulting to `NotSupported`,
  mirroring `fetch_quotes_batch`), letting batch spark data flow through
  `CHART` routing.
- `PriceStream::subscribe_with_source()` — a generic entry point over the new
  pluggable `StreamSource` trait, enabling non-Yahoo real-time price streams.
  `subscribe()` continues to default to Yahoo.

### Changed

- `Tickers::spark()` now dispatches through
  `ProviderSet::fetch(Capability::CHART, ..)` (via `fetch_spark`) instead of
  calling Yahoo directly, so it honors `CHART` routing like every other chart
  path. Caching, fetch-guard dedup, and missing-symbol error tracking are
  preserved; Yahoo remains the default route.
- Internal: extracted a pluggable `StreamSource` trait
  (`src/streaming/source.rs`) with a `YahooStreamSource` reference impl from the
  Yahoo WebSocket client; `run_stream_loop` drives any source with
  auto-reconnect. The public `PriceStream` API is unchanged.

### Removed

- **`Fetch::All`** — deprecated since v2.6.0 as an alias for `Fetch::Parallel`.
  Replace `Fetch::All` with `Fetch::Parallel` (identical behavior). Also removed
  a duplicate `[profile.release]` from the CLI manifest that Cargo ignored while
  warning on every build.

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment were
fixed in the library or its direct dependencies in this release.

## [2.7.0] - 2026-06-18

Adds two opt-in, offline-capable enrichment layers — response-field translation
and VADER sentiment scoring — plus a fully local machine-translation backend.
Both are feature-gated and default-off, so the default API surface is unchanged.

### Added

- **Translation** (`translation` feature) — post-processes responses so the
  existing `.lang()`/`.region()` builder surface actually localizes Yahoo's
  English-only natural-language fields (company summaries, sector/industry
  names, news titles, officer titles, transcripts). Symbols, codes, URLs, and
  numbers are never touched.
  - New `translation` module: `Lang` (BCP 47 tag parsing/normalization),
    `Translatable` trait (implemented by all text-bearing response models, and
    composes over `Vec<T>`/`Option<T>`), `TranslationBackend` trait +
    `set_backend` for plugging a custom engine, `translate(&mut value, lang)`
    for standalone values, and `preload()`.
  - Two-tier strategy: a zero-latency built-in dictionary (sector names,
    security types, officer titles across 11 languages) always applies; an
    optional ML backend handles free-form text. With no backend, free-form
    fields stay English and the dictionary tier still applies — enabling
    `translation` alone never breaks a response.
  - `ProvidersBuilder::lang()`/`.region()` set the language once and are
    inherited by every `ticker()`/`tickers()` handle; the tag is validated
    fail-fast at `build()` before any network call.
- **`translation-offline` feature** — a fully local CPU machine-translation
  backend built on opus-mt bilingual models (~48 languages) run through
  CTranslate2 with int8 weights, distributed as Argos packages. A small
  per-language model (~80–210 MB) is downloaded on first use and cached;
  every subsequent run is offline with no API key. Heavy native build (compiles
  CTranslate2 + SentencePiece from source — needs `cmake` and a C++ toolchain).
- **Sentiment scoring** (`sentiment` feature) — offline, keyless VADER
  lexicon-based scoring of news titles and earnings-transcript paragraphs.
  - New public types: `Sentiment` (`label`, `score`, `confidence`),
    `SentimentLabel` (`Bullish`/`Neutral`/`Bearish`), and `analyze_sentiment`
    for scoring arbitrary text.
  - `News` articles gain an optional `sentiment` field, populated automatically
    when the feature is enabled; transcript paragraphs are scored in place.
  - `Ticker::news_sentiment()` returns the average sentiment across recent
    headlines; `Transcript::overall_sentiment()` returns a length-weighted
    aggregate across a whole call.

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment were fixed in the library or its direct dependencies in this release. The offline translation backend downloads opus-mt models over HTTPS from the Argos package server on first use and caches them locally; no network call is made unless `translation-offline` is enabled and a non-English language is requested. Sentiment scoring is fully offline (bundled VADER lexicon) with no network access.

## [2.6.1] - 2026-05-27

### Added

- **Fuzz testing suite** (`fuzz/`): 10 fuzz targets covering core library types and indicators
  - `fuzz_quote`, `fuzz_chart`, `fuzz_financials`, `fuzz_options`, `fuzz_edgar`, `fuzz_discovery` — deserialization fuzzing for all major response types
  - `fuzz_indicators_ohlcv`, `fuzz_indicators_series`, `fuzz_patterns`, `fuzz_atr` — indicator computation fuzzing with arbitrary OHLCV inputs
- **`CONTRIBUTING.md`**: contribution guide covering bug reports, feature requests, dev setup, code style, and PR process

### Changed

- **`Quote<F: Format>`** — `Quote` (and the `FinancialData`, `DefaultKeyStatistics`, and `Price` sub-structs) is now generic over a compile-time `Format` type parameter (`Raw`, `Pretty`, or `Both`). Format selection moves from a runtime builder method to a type parameter at the call site: `ticker.quote::<Raw>()`, `ticker.quote::<Pretty>()`, `ticker.quote::<Both>()`.
  - Default format changed from `Both` to `Raw`
  - `finance-query-derive` is now a direct (non-optional) dependency; the `dataframe` feature no longer re-enables it
- Updated `SECURITY.md` supported version table: `2.5.x` → `2.6.x`

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment were fixed in the library or its direct dependencies in this release. The following supply-chain and infrastructure hardening changes were made:

- Docker runtime stages now run `apt-get upgrade` on every image build so OS-level packages (including `libgnutls30`, `libkrb5support0`, `libgcrypt20`) receive available security patches regardless of the pinned base image digest
- All GitHub Actions workflow steps pinned to exact release-tag SHAs (`harden-runner` → v2.19.3, `actions/checkout` → v6.0.2, `docker/setup-buildx-action` → v3.12.0, `actions/upload-artifact` → v6.0.0, `codeql-action/upload-sarif` → v3.36.0, `cargo-deny-action` → v2.0.19, `rust-cache` → v2.9.1) so `zizmor` ref-version-mismatch checks pass
- `once_cell` replaced with `std::LazyLock` from the standard library, removing the external dependency for lazy initialization
- Documentation build pinned with `pip install --require-hashes` from `docs/requirements.txt` (generated with `pip-compile --generate-hashes`), closing a Scorecard Pinned-Dependencies finding

## [2.6.0] - 2026-05-21

Introduces a multi-provider data-aggregation architecture. **This is a breaking change to the public API** — see Migration below.

### Added

- **`Providers` / `ProvidersBuilder`** (`finance_query::Providers`) — central entry point: configure providers once, then create many domain handles that share the same connections.
  - Capability routing: `.route(Capability::QUOTE, &[Provider::Polygon, Provider::Yahoo])`
  - Fetch strategies: `.fetch(Fetch::Sequential)` (try in order, first success wins) or `Fetch::Parallel` (race concurrently)
  - Shared knobs: `.timeout(...)`, `.proxy(...)`, etc.
- **New public types:** `Provider`, `Fetch`, `Capability`, `Providers`, `ProvidersBuilder`.
- **Domain handles**, all constructed via the `Providers` factory and feature-gated:
  - `ForexPair` (`providers.forex("USD", "EUR")`) → `ForexQuote`
  - `CryptoCoin` (`providers.crypto("bitcoin")`) → `CryptoQuote`
  - `EconomicIndicator` (`providers.economic("REAL_GDP")`) → `EconomicSeries`
  - `Index` (`providers.index("SPY")`) → `IndexQuote`
  - `FuturesContract` (`providers.futures("NQ=F")`) → `FuturesQuote`
  - `Commodity` (`providers.commodity("WHEAT")`) → `CommodityQuote`
  - `Filings` (`providers.filings("AAPL")`) → `ProviderFilings` (SEC EDGAR, always available)
- **Multi-provider batch API** via `providers.tickers([...])`.
- `Ticker::financials()` for financial statements through provider dispatch.
- Automatic EDGAR routing for the `FILINGS` capability when no other provider is configured.

### Changed

- **Provider routing now lives on `ProvidersBuilder`.** `Ticker`/`Tickers` builders are the Yahoo-only fast path; routed instances are created with `providers.ticker(symbol)` / `providers.tickers([...])`.
- Adapters reorganized into capability subdirectories (`src/adapters/<provider>/<capability>/`) and are now `pub(crate)` — they are no longer part of the public API.
- Public models reorganized into capability-based directories.
- `quote()` returns a single unified `Quote` instead of provider-specific result types.
- Quotes, charts, events, financials, and indicators are lazily fetched and cached through the provider layer.

### Removed

- **Per-provider `Ticker` handles introduced in 2.5.1**: `Ticker::polygon()`, `Ticker::fmp()`, `Ticker::alphavantage()` and the `PolygonHandle` / `FmpHandle` / `AlphaVantageHandle` types. Provider selection is now declared via capability routing on `ProvidersBuilder`.
- Direct public access to adapter modules (adapters are now `pub(crate)`).
- Legacy client modules and provider-specific public types, replaced by the unified provider layer.

### Migration

```rust
// Before (2.5.x): per-provider handle on Ticker
let ticker = Ticker::new("AAPL").await?;
let snapshot = ticker.polygon().snapshot().await?;

// After (2.6.0): route capabilities on Providers, then create the ticker
let providers = Providers::builder()
    .route(Capability::QUOTE, &[Provider::Polygon, Provider::Yahoo])
    .fetch(Fetch::Sequential)
    .build().await?;
let ticker = providers.ticker("AAPL").build().await?;
let quote = ticker.quote().await?;
```

The Yahoo-only fast path is unchanged: `Ticker::new("AAPL")` and `Ticker::builder("AAPL")` still work without configuring providers.

## [2.5.1] - 2026-05-06

The `Ticker` adapter handle integration in this release was contributed by [@Johnson-f](https://github.com/Johnson-f) in [#133](https://github.com/Verdenroz/finance-query/pull/133).

### Added

- **Typed adapter handles on `Ticker`** for explicit provider access:
  - `Ticker::polygon()` → `PolygonHandle` (feature: `polygon`)
  - `Ticker::fmp()` → `FmpHandle` (feature: `fmp`)
  - `Ticker::alphavantage()` → `AlphaVantageHandle` (feature: `alphavantage`)
- **Curated single-symbol adapter methods** on the new handles (28 total):
  - `PolygonHandle`: `snapshot`, `aggregates`, `previous_close`, `last_trade`, `news`, `dividends`, `splits`, `financials`, `details`
  - `FmpHandle`: `quote`, `historical`, `intraday`, `income_statement`, `balance_sheet`, `cash_flow`, `key_metrics`, `ratios`, `profile`, `news`
  - `AlphaVantageHandle`: `quote`, `intraday`, `daily`, `daily_adjusted`, `weekly`, `weekly_adjusted`, `monthly`, `monthly_adjusted`, `overview`

### Changed

- Improved type safety for adapter handle parameters:
  - `FmpHandle::intraday(...)` now uses `IntradayInterval` instead of a free-form string
  - `PolygonHandle::financials(...)` now uses `FinancialPeriod` instead of a free-form string
  - New enums are re-exported from the crate root for downstream use

## [2.5.0] - 2026-05-02

The adapter additions in this release were contributed by [@Johnson-f](https://github.com/Johnson-f) in [#132](https://github.com/Verdenroz/finance-query/pull/132).

### Added

- **Alpha Vantage adapter** (`finance_query::adapters::alphavantage`, feature: `alphavantage`)
  - Core stocks: intraday/daily/weekly/monthly time series (raw + adjusted), global quote, bulk quotes, symbol search, market status
  - Options: realtime and historical chains with greeks
  - Forex: exchange rates and FX time series
  - Crypto: intraday, daily, weekly, and monthly OHLCV series
  - Commodities: WTI, Brent, natural gas, copper, aluminum, wheat, corn, cotton, sugar, coffee, composite index
  - Economic indicators: GDP, CPI, Treasury yield, Fed funds rate, unemployment, nonfarm payroll
  - Alpha Intelligence: news sentiment, earnings call transcripts, top gainers/losers/most-active
  - Fundamentals: company overview, ETF profile, income/balance/cash flow statements, earnings history, dividends, splits, IPO/earnings calendars
  - Technical indicators: 50+ typed wrappers — SMA, EMA, RSI, MACD, BBANDS, STOCH, ADX, and more
  - Singleton: `alphavantage::init(api_key)` / `init_with_timeout(api_key, timeout)` — call once at startup; rate-limited to 1 req/sec by default

- **Polygon.io adapter** (`finance_query::adapters::polygon`, feature: `polygon`)
  - Stocks: aggregate bars, tick-level trades, NBBO quotes, snapshots, fundamentals (balance sheets, income, cash flow, ratios, short interest), corporate actions (dividends, splits, IPOs), SEC filings (10-K, 8-K, risk factors), news with sentiment, technical indicators
  - Options: aggregates, contracts, chain/contract snapshots with greeks, trades/quotes, indicators
  - Forex: aggregates, quotes, currency conversion, snapshots, indicators
  - Crypto: aggregates, trades, snapshots, indicators
  - Indices: aggregates, snapshots, indicators
  - Futures: aggregates, contracts/products/schedules, snapshots, trades/quotes
  - Economy: inflation, inflation expectations, labor market data, Treasury yields
  - Reference: ticker details, types, related tickers, exchanges, condition codes, market holidays/status
  - Partner data: Benzinga analyst ratings/insights/consensus/guidance/earnings/news; ETF Global analytics, constituents, flows, profiles
  - WebSocket streaming (`polygon::websocket`): real-time trades, quotes, per-second/minute aggregates for all asset classes
  - Cursor-based pagination via `get_all_pages<T>()` with configurable safety cap
  - Singleton: `polygon::init(api_key)` / `init_with_timeout(api_key, timeout)`

- **Financial Modeling Prep adapter** (`finance_query::adapters::fmp`, feature: `fmp`)
  - Fundamentals: income statement, balance sheet, cash flow (standard, as-reported, and full financial)
  - Analysis: financial ratios, key metrics, enterprise value, DCF, company rating, financial growth
  - Company: profile, key executives, market cap, outlook, peers, delisted companies
  - Prices: real-time quotes, batch quotes, historical daily/intraday (1min–4hour)
  - Dividends and splits: full historical records
  - Technical indicators: SMA, EMA, WMA, DEMA, TEMA, Williams %R, RSI, ADX, MACD (daily + intraday)
  - Calendars: earnings, IPO, stock split, dividend, economic
  - News: stock news, FMP articles, press releases, crypto/forex news
  - Insider trading: SEC Form 4, CIK mapper, insider RSS, fail-to-deliver, congressional trading
  - Institutional: holders, ETF/mutual fund holders, Form 13F
  - Fund holdings: ETF sector/country weightings and holdings
  - Estimates: analyst estimates/recommendations, earnings surprises, stock grades, earnings transcripts
  - Market performance: sector/industry PE ratios, sector performance, gainers, losers, most active
  - Crypto, forex, commodities: quotes, available symbols, historical daily/intraday
  - ETF and mutual funds: quotes, available lists, historical prices
  - Indexes: major indexes, S&P 500/Nasdaq/Dow constituents (current + historical)
  - Screener: stock screener (market cap, sector, country, etc.), symbol search, CIK search
  - Advanced: SIC codes, COT reports/analysis
  - Bulk: bulk income statements, balance sheets, cash flow, ratios, key metrics, profiles
  - Singleton: `fmp::init(api_key)` / `init_with_timeout(api_key, timeout)`

- **Shared adapter infrastructure** (`finance_query::adapters`):
  - Consistent singleton pattern across all three providers: `OnceLock` + shared token-bucket `RateLimiter`
  - Percent-encoded URL path segments (`adapters::common`) for safe handling of complex symbols (options tickers, forex pairs)
  - All adapters feature-gated — zero compile-time cost when the feature is not enabled
  - Full mockito test coverage — no API key or network access required to run tests

### Fixed

- `ScreenerQuote::short_name` now defaults to `""` when Yahoo Finance omits the `shortName` field, preventing parse failures for predefined screeners (`DayGainers`, `MostActives`, etc.)
- `TimeRange::Max` with `Interval::OneDay` or `Interval::OneWeek` now chunks requests into sequential 10-year periods to avoid Yahoo Finance response truncation
- Security: bumped `rustls-webpki` 0.103.10 → 0.103.13 (RUSTSEC-2026-0098, RUSTSEC-2026-0099, RUSTSEC-2026-0104: name constraint and CRL parsing vulnerabilities in TLS certificate verification)
- Security: bumped `rand` 0.8.5 → 0.8.6, 0.9.2 → 0.9.4, 0.10.0 → 0.10.1 (RUSTSEC-2026-0097: unsoundness with custom global loggers)

## [2.4.3] - 2026-03-27

### Changed

- **Backtesting engine**: indicator computation now runs in parallel via rayon when ≥4 indicators and ≥1000 bars — no API change, automatic speedup for large backtests
- **Backtesting engine**: price series (highs, lows, volumes, opens) extracted in a single pass over candles rather than separate iterations per series
- **Monte Carlo**: per-simulation passes merged into a single allocation-free loop; no intermediate `Vec` per sim
- **Bayesian optimizer**: reduced allocations in Nadaraya-Watson surrogate evaluation
- **`IndicatorsSummary`**: pre-computed dense intermediates (`rsi_raw`, `atr_raw`) now reused across correlated indicators, eliminating redundant passes through the price series
- **Indicators — O(N) rewrites**: ADX, Keltner Channels, Stochastic, RSI, WMA, ATR, Ichimoku, Supertrend no longer allocate intermediate `Vec` buffers; all operate in a single pass
- **`keltner_channels`**: public function now delegates to `atr_raw` internally, avoiding a `Vec<Option<f64>>` round-trip through the `atr` wrapper
- HTTP clients simplified: deduplicated status-check helpers across Yahoo, EDGAR, and CoinGecko; endpoint parameter handling consolidated

### Fixed

- WebSocket streaming: reconnect delay was hardcoded; now configurable via `subscribe_inner` to allow proper isolation in tests

## [2.4.2] - 2026-03-24

### Fixed

- `CompanyFacts::cik` now deserializes correctly when the SEC EDGAR API returns the field as a zero-padded string (e.g. `"0001835724"`) instead of a number — fixes ~92 symbols that previously failed deserialization
- Bumped `aws-lc-sys` 0.35.0 → 0.39.0 and `rustls-webpki` 0.103.8 → 0.103.10 (security: RUSTSEC-2026-0044 through -0049)

## [2.4.1] - 2026-03-18

### Added

- **`Ticker::chart_range(interval, start, end)`** — fetch chart data using absolute Unix timestamps instead of a named `TimeRange`
  - Auto-chunking: intraday intervals (1m/5m/15m/30m/1h) that exceed Yahoo Finance's native window are automatically split into 7-day chunks, fetched in parallel, and merged (sorted + deduplicated, events accumulated across all chunks)
  - Parameter validation: returns `InvalidParameter` if `start >= end`

### Fixed

- `range_to_cutoff` no longer panics on missing cutoff values — `.unwrap()` replaced with safe fallback

## [2.4.0] - 2026-03-09

### Added

#### Backtesting Engine — Major Expansion

- **Order types** (`Signal`): limit, stop, and stop-limit entry orders in addition to market orders
  - `Signal::buy_limit(ts, px, limit_price)` — fill only if price reaches limit
  - `Signal::buy_stop(ts, px, stop_price)` — fill when price breaks above stop
  - `Signal::buy_stop_limit(ts, px, stop, limit)` — trigger at stop, fill at limit or better
  - `Signal::sell_limit` / `sell_stop` for exit orders
  - `.expires_in_bars(n)` — pending order auto-cancels after N bars (GTC by default)
- **Per-trade bracket orders** on `Signal`: override global config stop-loss / take-profit / trailing-stop per individual signal
  - `.stop_loss(pct)`, `.take_profit(pct)`, `.trailing_stop(pct)` builder methods on `Signal`
- **Scale in / scale out** (`Signal::scale_in(fraction, ...)` / `Signal::scale_out(fraction, ...)`) — pyramid trading with configurable position fraction
- **Signal tagging** (`.tag("name")`) — label signals/trades for post-backtest filtering via `BacktestResult::trades_by_tag` / `metrics_by_tag` / `all_tags`
- **`StrategyBuilder` new methods**:
  - `.regime_filter(condition)` — suppress entry signals unless all regime conditions pass
  - `.with_short(entry, exit)` — define a separate short leg with independent entry/exit conditions
  - `.warmup(bars)` — skip the first N bars before generating signals
- **Ensemble Strategy** (`src/backtesting/strategy/ensemble.rs`):
  - `EnsembleStrategy` — combine 2+ member strategies with configurable voting
  - `EnsembleMode` enum: `WeightedMajority` (default), `Unanimous`, `AnySignal`, `StrongestSignal`
- **Higher-Timeframe (HTF) Conditions** (`src/backtesting/refs/htf.rs`):
  - `htf(interval, condition)` — evaluate a condition on a coarser timeframe within a lower-TF strategy
  - `htf_region(interval, region, condition)` — with explicit exchange region
  - `resample(candles, interval, utc_offset_secs)` utility for manual candle aggregation
- **Advanced performance metrics** on `PerformanceMetrics` (all `#[non_exhaustive]`, non-breaking):
  - `winning_trades`, `losing_trades`, `largest_win`, `largest_loss`
  - `max_consecutive_wins`, `max_consecutive_losses`
  - `total_signals`, `executed_signals`
  - `avg_trade_return_pct`
  - `kelly_criterion`, `sqn` (System Quality Number), `expectancy`
  - `omega_ratio`, `tail_ratio`, `recovery_factor`, `ulcer_index`, `martin_ratio`
- **`BacktestResult` extensions**:
  - `diagnostics: Vec<String>` — engine warnings and notes (e.g., rejected orders, skipped bars)
  - `rolling_sharpe(window)`, `drawdown_series()`, `rolling_win_rate(window)` — rolling analytics
  - `by_year()`, `by_month()`, `by_day_of_week()` — temporal breakdown returning `PerformanceMetrics`
  - `trades_by_tag(tag)`, `metrics_by_tag(tag)`, `all_tags()` — tag-based filtering
- **`BacktestConfig` new fields** (all `#[non_exhaustive]`, non-breaking):
  - `spread_pct` — bid-ask spread cost, half applied per side
  - `transaction_tax_pct` — one-time purchase tax (e.g. UK stamp duty, buy-side only)
  - `max_positions: Option<usize>` — cap concurrent open positions across the engine
  - `bars_per_year: f64` — annualisation denominator (default `252.0`)
  - `commission_fn: Option<CommissionFn>` — custom `fn(size, price) -> commission` overrides flat + pct
  - `BacktestConfig::zero_cost()` — convenience constructor with all friction zeroed
- **`BacktestComparison`** (`src/backtesting/comparison.rs`): rank multiple `BacktestResult` values side-by-side
  - `BacktestComparison::new().add(label, result).ranked_by(metric)` → `ComparisonReport`
  - `ComparisonReport`: `winner()`, `table()` → `&[ComparisonRow]`, `winner_row()`
- **Parameter Optimizer** (`src/backtesting/optimizer/`):
  - `GridSearch` — exhaustive search over all parameter combinations, parallelised with rayon
  - `BayesianSearch` (SAMBO) — Latin Hypercube Sampling init → Nadaraya-Watson surrogate → UCB acquisition; efficient for large/continuous parameter spaces
  - `ParamRange`: `int_range` / `float_range` (grid), `int_bounds` / `float_bounds` (Bayesian)
  - `OptimizeMetric` enum: `TotalReturn`, `SharpeRatio`, `SortinoRatio`, `CalmarRatio`, `ProfitFactor`, `WinRate`, `MinDrawdown`
  - `OptimizationReport`: `best`, `results` (sorted), `convergence_curve`, `n_evaluations`, `skipped_errors`
- **Walk-Forward Validation** (`src/backtesting/walk_forward.rs`):
  - `WalkForwardConfig::new(grid, config).in_sample_bars(n).out_of_sample_bars(n).run(...)`
  - `WalkForwardReport`: `aggregate_metrics`, `consistency_ratio`, `windows` (per-window IS/OOS results)
- **Monte Carlo Simulation** (`src/backtesting/monte_carlo.rs`):
  - `MonteCarloConfig::new().num_simulations(n).method(m).seed(s).run(&result)`
  - `MonteCarloMethod` enum: `IidShuffle` (default), `BlockBootstrap { block_size }`, `StationaryBootstrap { mean_block_size }`, `Parametric`
  - `MonteCarloResult`: `total_return`, `max_drawdown`, `sharpe_ratio`, `profit_factor` — each a `PercentileStats` (p5/p25/p50/p75/p95/mean)
  - Internal `Xorshift64` PRNG — no `rand` dependency
- **Portfolio Backtesting** (`src/backtesting/portfolio/`): full multi-symbol portfolio engine
  - `PortfolioEngine::new(config).run(&symbol_data, factory)` → `PortfolioResult`
  - `PortfolioConfig`: wraps `BacktestConfig` with `max_total_positions`, `max_allocation_per_symbol`, `rebalance`
  - `RebalanceMode` enum: `AvailableCapital` (default), `EqualWeight`, `CustomWeights(HashMap<String, f64>)`
  - `SymbolData::new(symbol, candles).with_dividends(divs)` — per-symbol data with optional dividend reinvestment
  - `PortfolioResult`: `symbols: HashMap<String, BacktestResult>`, `portfolio_equity_curve`, `portfolio_metrics`, `allocation_history`
  - `Tickers::backtest(interval, range, config, factory)` — fetches charts and dividends automatically, then runs `PortfolioEngine`

### Fixed

- Commission and slippage now correctly account for bid-ask spread as a separate cost component
- Portfolio engine dividend cash accounting — dividends now correctly added to available cash when `reinvest_dividends` is false
- Indicator smoothing: all indicators now accept fully customisable periods; no hardcoded defaults remain in public API

## [2.3.0] - 2026-02-25

### Added
- **Fear & Greed Index** (`finance::fear_and_greed()`): CNN Fear & Greed index via alternative.me — keyless, no init required
  - `FearAndGreed` response struct with score, label, and timestamp
  - `GET /v2/fear-and-greed` server endpoint
- **FRED Module** (`finance_query::fred`): Federal Reserve Economic Data integration (feature: `fred`)
  - `fred::init(api_key)` / `fred::init_with_timeout(api_key, timeout)` for one-time setup
  - `fred::series(id)` — any FRED time series by ID (e.g., `"FEDFUNDS"`, `"CPIAUCSL"`, `"GDP"`)
  - `fred::treasury_yields(year)` — daily US Treasury yield curve from treasury.gov (keyless)
  - `TreasuryYield` with full maturity ladder: 1m, 3m, 6m, 1y, 2y, 3y, 5y, 7y, 10y, 20y, 30y (all `Option<f64>`)
  - Rate limited to 2 req/sec per FRED guidelines
  - `GET /v2/fred/series/{id}` and `GET /v2/fred/treasury-yields?year=<u32>` server endpoints
- **CoinGecko Module** (`finance_query::crypto`): CoinGecko cryptocurrency market data (feature: `crypto`)
  - Keyless, lazy-init singleton — no init required
  - `crypto::coins(vs_currency, count)` — top N coins by market cap
  - `crypto::coin(id, vs_currency)` — single coin by CoinGecko ID
  - Rate limited to 30 req/min (CoinGecko free tier)
  - `GET /v2/crypto/coins?vs_currency=usd&count=50` and `GET /v2/crypto/coins/{id}` server endpoints
- **RSS/Atom Feeds Module** (`finance_query::feeds`): News feed aggregation (feature: `rss`)
  - `feeds::fetch(source)` — single named or custom feed
  - `feeds::fetch_all(sources)` — concurrent fetch, deduplicated, sorted newest-first
  - 30+ named `FeedSource` variants: `FederalReserve`, `SecPressReleases`, `SecFilings(form_type)`, `MarketWatch`, `Cnbc`, `Bloomberg`, `FinancialTimes`, `NytBusiness`, `GuardianBusiness`, `Investing`, `Bea`, `Ecb`, `Cfpb`, `WsjMarkets`, `Fortune`, `BusinessWire`, `CoinDesk`, `CoinTelegraph`, `TechCrunch`, `HackerNews`, `OilPrice`, `CalculatedRisk`, `Scmp`, `NikkeiAsia`, `BankOfEngland`, `VentureBeat`, `YCombinator`, `TheEconomist`, `FinancialPost`, `FtLex`, `RitholtzBigPicture`, `Custom(url)`
  - `FeedEntry` fields: `title`, `url`, `published` (RFC 3339), `summary`, `source`
  - `GET /v2/feeds?sources=<csv>&form_type=<str>` server endpoint
- **Risk Analytics Module** (`finance_query::risk`): Standalone risk metrics (feature: `risk`)
  - `Ticker::risk(interval, range, benchmark)` — full risk summary via `RiskSummary`
  - `RiskSummary` fields: `var_95`, `var_99`, `parametric_var_95`, `sharpe`, `sortino`, `calmar`, `beta`, `max_drawdown`, `max_drawdown_recovery_periods`
  - Standalone functions: `historical_var`, `parametric_var`, `sharpe_ratio`, `sortino_ratio`, `calmar_ratio`, `beta`, `max_drawdown`
  - Pure computation on `&[f64]` or `&[Candle]` — no network calls
  - `GET /v2/risk/{symbol}?interval=&range=&benchmark=` server endpoint
- **Dividend Analytics** (`Ticker::dividend_analytics(range)`): Pure computed analytics over dividend history
  - `DividendAnalytics` fields: `total_paid`, `payment_count`, `average_payment`, `cagr`, `last_payment`, `first_payment`
  - No additional network call — computed from cached dividend data
  - Injected into `GET /v2/dividends/{symbol}` response
- **Typed Screener Query API**: Fully type-safe screener query builder replacing stringly-typed API
  - `EquityScreenerQuery` and `FundScreenerQuery` builders with typed field enums
  - `EquityField` enum: ~80 fields (price, volume, PE, PEG, debt ratios, ESG, etc.)
  - `FundField` enum: ~10 fund-specific fields
  - `ScreenerFieldExt` trait: `.eq_str()`, `.gt()`, `.lt()`, `.between()`, and more operators
  - `ConditionValue`, `QueryCondition`, `QueryGroup`, `QueryOperand` moved to `models::screeners::condition`
  - `QuoteType`, `SortType` moved to `models::screeners::query`
  - `ScreenerFundCategory`, `ScreenerPeerGroup` value enums added

### Changed
- **Breaking**: `Sector` response struct renamed to `SectorData`
  - Update imports: `use finance_query::Sector` → `use finance_query::SectorData`
- **Breaking**: `Industry` response struct renamed to `IndustryData`
  - Update imports: `use finance_query::Industry` → `use finance_query::IndustryData`
- **Breaking**: `SectorType` enum renamed to `Sector` (selector enum in `constants`)
  - Update imports: `use finance_query::SectorType` → `use finance_query::Sector`
- **Breaking**: `ScreenerType` enum renamed to `Screener`
  - Update imports: `use finance_query::ScreenerType` → `use finance_query::Screener`
- **Breaking**: `Operator`, `LogicalOperator`, `QuoteType`, `SortType` moved out of `constants::screener_query` into `models::screeners`
  - `constants::screener_query` module removed; all types re-exported from `finance_query` root
- **Breaking**: `ScreenerQuery` replaced by `EquityScreenerQuery` / `FundScreenerQuery` for typed screener queries
  - Old `QueryCondition::new("field", Operator::Gt).value(n)` → `EquityField::Price.gt(n)`
  - `finance::custom_screener(query)` now accepts `impl Into<ScreenerQuery>`

## [2.2.1] - 2026-02-21

### Added
- **Candlestick Pattern Recognition** (`finance_query::indicators::patterns`): Detects 20 common single-, double-, and triple-bar patterns across OHLCV candle data
  - `patterns(&candles)` — standalone function returning `Vec<Option<CandlePattern>>` aligned 1:1 with the input slice
  - `Chart::patterns()` — extension method on `Chart` for ergonomic use
  - `CandlePattern` enum (20 variants, `#[non_exhaustive]`, serde-serializable): `MorningStar`, `EveningStar`, `ThreeWhiteSoldiers`, `ThreeBlackCrows`, `BullishEngulfing`, `BearishEngulfing`, `BullishHarami`, `BearishHarami`, `PiercingLine`, `DarkCloudCover`, `TweezerTop`, `TweezerBottom`, `Hammer`, `InvertedHammer`, `HangingMan`, `ShootingStar`, `BullishMarubozu`, `BearishMarubozu`, `Doji`, `SpinningTop`
  - `PatternSentiment` enum (`Bullish` / `Bearish` / `Neutral`) accessible via `CandlePattern::sentiment()`
  - Precedence rule: three-bar patterns take priority over two-bar, which take priority over one-bar
  - Re-exported from `finance_query` root under the `indicators` feature flag
- **`?patterns=true` query parameter** on `GET /v2/chart/{symbol}` and `GET /v2/charts`: injects a per-candle `patterns` array into the JSON response; `null` entries mean no pattern was detected on that bar
- OpenAPI spec updated with new query parameter and 20-variant nullable string enum schema

### Changed
- Updated `polars` dependency `0.52 → 0.53` with associated type conversion fix in DataFrame operations

## [2.2.0] - 2026-02-14

### Added
- **EDGAR Module** (`finance_query::edgar`): Complete SEC EDGAR integration
  - Singleton client with automatic rate limiting (10 req/sec per SEC guidelines)
  - `edgar::init(email)` / `edgar::init_with_config(email, app, timeout)` for one-time setup
  - `edgar::resolve_cik(symbol)` — resolves ticker symbols to CIK numbers (cached)
  - `edgar::submissions(cik)` — full filing history + company metadata (~1000 recent filings)
  - `edgar::company_facts(cik)` — structured XBRL financial data (us-gaap, ifrs, dei taxonomies)
  - `edgar::search(query, forms, start_date, end_date)` — full-text filing search with pagination (`from`, `size`)
  - DataFrame conversion methods for all EDGAR models (feature-gated via `dataframe`)
- **Extended `Tickers` Batch API**: New batch methods with caching
  - `dividends(range)`, `splits(range)`, `capital_gains(range)`
  - `financials(statement, freq)`, `news()`, `recommendations(limit)`, `options(date)`
  - `indicators(interval, range)` (feature-gated via `indicators`)
  - `charts_range(interval, start, end)` for Unix timestamp-based batch chart fetching
- **`Ticker::chart_range(interval, start, end)`**: Single-ticker chart fetch by Unix timestamps
- **Builder enhancements**: `TickersBuilder::cache(ttl)`, `TickersBuilder::max_concurrency(n)`, `TickersBuilder::client(handle)`
- **New server batch endpoints** mirroring extended `Tickers` API:
  - `GET /v2/charts`, `/v2/dividends`, `/v2/splits`, `/v2/capital-gains`
  - `GET /v2/financials`, `/v2/recommendations`, `/v2/options`, `/v2/indicators`
- **New EDGAR server endpoints**:
  - `GET /v2/edgar/cik/{symbol}`, `GET /v2/edgar/submissions/{symbol}`
  - `GET /v2/edgar/facts/{symbol}`, `GET /v2/edgar/search`
  - Requires `EDGAR_EMAIL` environment variable
- **CLI `edgar` command** (`fq edgar`): Unified TUI viewer for submissions, company facts, and search
  - Replaces the `filings` command
  - Email persisted to local config (`~/.config/fq/config.toml`)

### Changed
- **Breaking**: `YahooError` renamed to `FinanceError` to reflect multi-source data
  - `type Error = FinanceError` alias updated accordingly
  - Update any direct imports: `use finance_query::YahooError` → `use finance_query::FinanceError`
- **Breaking**: `Ticker::quote()` and `Tickers::quotes()` / `Tickers::quote()` no longer accept `include_logo: bool`
  - Request logos via the builder instead: `Ticker::builder("AAPL").logo().build().await?`
- **Breaking**: `Tickers::symbols()` now returns `Vec<&str>` instead of `&[String]`
- **Breaking**: `Candle` and `Exchange` JSON serialization now uses `camelCase` field names
- CLI version bumped to `0.2.0`

### Deprecated
- `Ticker::sec_filings()` — use `edgar::submissions(cik)` for comprehensive SEC filing data

### Fixed
- Empty string deserialization in JSON responses no longer causes parse failures

## [2.1.0] - 2026-01-13

### Added
- **Backtesting Framework**: Comprehensive strategy testing engine
  - Signal-based entry/exit conditions with flexible configuration
  - Performance metrics including Sharpe ratio, max drawdown, win rate, profit factor
  - Pre-built strategies: SMA crossover, RSI, Bollinger Bands, MACD, trend following
  - Position management with configurable sizing and commission
  - Detailed trade-by-trade analysis
- **Indicators Module**: Refactored indicator calculations into dedicated module
  - 40+ technical indicators (RSI, MACD, Bollinger Bands, ADX, Stochastic, etc.)
  - Three usage patterns: summary API, chart extensions, direct functions
  - Optimized performance with vectorized calculations
  - Support for custom periods and parameters
- **Spark Endpoint**: Batch sparkline data retrieval
  - Efficient mini-chart data for multiple symbols
  - Optimized for watchlist displays
  - `/v2/spark` endpoint for server integration
- **Market Hours Enhancements**: Overnight trading hours display
  - Pre-market and after-hours session information
  - Real-time market status updates

### Changed
- **Breaking**: Indicators moved from `models::indicators` to top-level `indicators` module
  - Update imports: `use finance_query::models::indicators::*` → `use finance_query::indicators::*`
  - Old module still works but is deprecated
- **Breaking**: Indicator API simplified and more flexible
  - Chart extension methods now take period parameters
  - Summary API provides pre-computed indicators with standard periods
- Improved error messages for invalid time ranges and intervals

### Fixed
- Chart rendering with dynamic range and interval selection
- Indicator calculations for edge cases with insufficient data

### Documentation
- Complete rewrite of indicators documentation
- Added backtesting guide with examples
- Updated all code examples to use new indicator module

## [2.0.1] - 2025-12-31

### Added
- Production hosting at https://finance-query.com
  - Automatic HTTPS with Caddy reverse proxy
  - REST API at `/v2/*`
  - WebSocket streaming at `/v2/stream`

### Changed
- Updated all documentation to reference new hosted API

### Deprecated
- Legacy AWS endpoint (`https://43pk30s7aj.execute-api.us-east-2.amazonaws.com/prod`)
- Legacy Render endpoint (`https://finance-query.onrender.com`)

### Fixed
- Health check endpoint routing
- Docker image naming consistency

## [2.0.0] - 2025-12-31

### Added
- Initial v2.0 release with major API redesign
- Comprehensive quote data with 30+ modules
- Historical chart data with multiple intervals
- Real-time WebSocket streaming
- Company fundamentals and financials
- Options chain data
- News and analyst recommendations

[Unreleased]: https://github.com/Verdenroz/finance-query/compare/v3.2.0...HEAD
[3.2.0]: https://github.com/Verdenroz/finance-query/compare/v3.1.0...v3.2.0
[3.1.0]: https://github.com/Verdenroz/finance-query/compare/v3.0.0...v3.1.0
[3.0.0]: https://github.com/Verdenroz/finance-query/compare/v2.8.0...v3.0.0
[2.8.0]: https://github.com/Verdenroz/finance-query/compare/v2.7.1...v2.8.0
[2.7.1]: https://github.com/Verdenroz/finance-query/compare/v2.7.0...v2.7.1
[2.7.0]: https://github.com/Verdenroz/finance-query/compare/v2.6.1...v2.7.0
[2.6.1]: https://github.com/Verdenroz/finance-query/compare/v2.6.0...v2.6.1
[2.6.0]: https://github.com/Verdenroz/finance-query/compare/v2.5.1...v2.6.0
[2.5.1]: https://github.com/Verdenroz/finance-query/compare/v2.5.0...v2.5.1
[2.5.0]: https://github.com/Verdenroz/finance-query/compare/v2.4.3...v2.5.0
[2.4.3]: https://github.com/Verdenroz/finance-query/compare/v2.4.2...v2.4.3
[2.4.2]: https://github.com/Verdenroz/finance-query/compare/v2.4.1...v2.4.2
[2.4.1]: https://github.com/Verdenroz/finance-query/compare/v2.4.0...v2.4.1
[2.4.0]: https://github.com/Verdenroz/finance-query/compare/v2.3.0...v2.4.0
[2.3.0]: https://github.com/Verdenroz/finance-query/compare/v2.2.1...v2.3.0
[2.2.1]: https://github.com/Verdenroz/finance-query/compare/v2.2.0...v2.2.1
[2.2.0]: https://github.com/Verdenroz/finance-query/compare/v2.1.0...v2.2.0
[2.1.0]: https://github.com/Verdenroz/finance-query/compare/v2.0.1...v2.1.0
[2.0.1]: https://github.com/Verdenroz/finance-query/compare/v2.0.0...v2.0.1
[2.0.0]: https://github.com/Verdenroz/finance-query/releases/tag/v2.0.0
