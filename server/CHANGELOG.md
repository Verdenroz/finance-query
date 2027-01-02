# Server Changelog

All notable changes to the `finance-query-server` Axum HTTP/WebSocket/GraphQL
server will be documented in this file. The server isn't published
independently (it's a deployed binary, not a crate) — its version number is
bumped in lockstep with the root [`CHANGELOG.md`](../CHANGELOG.md) via
`make bump`, so version numbers and dates here match that file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

## [4.0.0-rc.4] - 2027-01-02

Blank, empty and zero inputs answer 400 on every surface, a 429 from an
upstream limit answers in the rate limiter's shape, results carry the
symbol spelling the caller sent, and the calendar reports a failed
economic fetch. The OpenAPI spec moves to 8.0.0 because
`retryAfterSeconds` is no longer on every 429. Clients that read the
upstream detail from a 429's `error`, or that relied on an empty answer
to a blank or zero input, must update.

### Changed

- **A 429 caused by an upstream rate limit uses the `RateLimitError`
  shape.** `error` is "Rate limit exceeded", the upstream detail is in
  `message`, and `retryAfterSeconds` with the `Retry-After` header is sent
  only when the provider gave a wait. GraphQL errors carry it as a
  `retryAfter` extension. The server's own per-IP limiter still always
  sends both (#1390).
- **Blank, empty and zero inputs answer 400.** An empty or all-blank
  `symbols` list, a blank symbol on any single-symbol route or root, a
  zero `limit` or page size, a negative GraphQL `transcripts(limit:)` or
  `edgarSearch(from:)`, a reversed `treasuryAuctions` or `edgarSearch`
  range, a batch symbol holding a comma, a blank or comma-holding coin
  id, `news(count: 0)`, `search(quotes: 0, news: 0)`, and a present but
  empty `feeds` or `feedStream` source list or a `priceStream` with no
  symbols. Subscription and feed input errors carry `BAD_REQUEST` and 400,
  and stream "unavailable" errors carry 502 (#1410).
- **Inputs read the way they were meant.** REST `region` parses in any
  case (`us`), the `edgarFacts` taxonomy matches in any case and skips
  repeated concepts, batch symbols are trimmed with blank entries dropped,
  and a blank options `date`, `metrics`, `concepts`, taxonomy, `forms`
  value or `risk` benchmark counts as omitted (#1410).
- **Results carry the caller's spelling** on a cache hit, for
  single-symbol roots, batch `quotes` and `spark`, calendar events and
  `fredSeries.id`. Cache keys fold ASCII case only and keep a preferred
  share (`TpC`) apart from its uppercase ticker (`TPC`), which Yahoo now
  receives as `T-PC` (#1407).
- **The calendar reports `economicError { message }`** when the economic
  release dates fail with a retriable error, and is not cached then. A
  retriable failure of an extra monthly options chain is listed in
  `errors` (#1408).
- **Symbol arguments over 128 characters answer 400**, as free-text
  arguments already did (#1385).
- **`gdeltNews` for a symbol under 5 characters answers 501**
  `NOT_SUPPORTED`, where it answered 400 (#1380). An unknown FRED series
  answers 404, where it answered 400 (#1381).
- **Stream commands get error frames.** A `/v2/stream` command naming
  nothing to do, or only blank symbols, gets an error and the socket
  stays open. A `/v2/feeds/stream` subscribe naming no source is refused
  instead of subscribing the defaults, and an empty unsubscribe releases
  nothing (#1403).
- **`/graphql/ws` refusals carry codes**: `RATE_LIMITED`/429 and
  `BAD_REQUEST`/400 for the operation cap. `websocket_connections_active`
  counts `/graphql/ws` sockets and only completed upgrades (#1403).
- **The calendar window ends on the New York date**, and `ytd` runs to
  December 31 of the New York year (#1401).
- Massive option `contractSymbol` values drop the `O:` prefix, and chart
  events combine rows that share a date (#1400).
- Batch `errors[]` messages are rendered like single-symbol errors, with
  no setup advice or request URLs (#1383).

### Fixed

- Symbol details without a CIK are cached for 15 minutes, trending,
  lookup and backtest responses with a failed enrichment or dividend fetch
  are not cached, and a sector list missing a sector is cached for at most
  120 seconds (#1404).
- A closed-market TTL ends at the next weekday 09:30 New York, and crypto
  pairs, currencies and futures always take the open TTL (#1404).
  `/v2/hours` expires at the next open or close (#1391).
- A Yahoo sector with no positive trailing P/E is listed with `pe: null`
  (#1404).
- Batch quotes whose logo fetch failed are not cached (#1408), and a
  lowercase symbol gets its logo on the per-symbol quote fallback (#1407).
- Lookup with a non-English `lang` translates the fields enrichment fills
  in (#1392).
- Symbols named only by an alert rule are released when the rules change,
  the first-frame limit counts distinct symbols, and two feed clients
  whose sources share a link both receive it (#1403).
- The stream and feed hubs no longer block every client on one stalled
  upstream, and stalled handshakes time out (#1389).
- The `/v2/stream` payload example, the `/v2/search` `quotes` default
  (10), and the `edgarFacts`, commodity, futures, short volume and
  earnings surprise descriptions match the code (#1406, #1412).
- The library fixes in the root changelog reach the matching routes.

## [4.0.0-rc.3] - 2026-12-28

Calendar and indices report the symbols that failed, upstream failures
answer 502, missing data answers 404, and the API follows the library's
rc.3 field changes. Clients
that read the calendar or indices list, an earnings surprise date or an
auction's record date must update; none are aliased.

### Changed

- **Calendar and indices return objects.** `GET /v2/calendar` returns
  `{events, errors}` and `GET /v2/indices` `{quotes, errors}` where they
  returned a bare array, and the GraphQL `calendar` and `indices` fields
  return `GqlCalendarBatch` and `GqlIndicesBatch`. A failed symbol is
  listed in `errors` with a message instead of vanishing (#1293).
- **Upstream failures answer 502** with code `BAD_GATEWAY`. A malformed or
  unexpected provider response, a feed parse error, an `ExternalApi`
  status or a provider error answered 500 with `INTERNAL_ERROR`, and an
  upstream HTTP error passed its own status through, such as a provider's
  400 or 503, with `SERVER_ERROR`. Upstream 404, 429 and 504 keep their
  status. Clients that retry on 500 or 503 should retry on 502 too
  (#1291).
- **`GET /v2/risk/{symbol}` defaults to one year**, where it covered one
  month or `DEFAULT_RANGE`. GraphQL `risk`'s `range` argument is optional
  and defaults to `ONE_YEAR` (#1290).
- **`earningsSurprises` returns `periodEnd` and `reportDate`** in place of
  `date`: the quarter the result covers and the day it was announced
  (#1227).
- **Treasury auctions come from TreasuryDirect** and drop `recordDate`.
  FiscalData's tables stopped updating in October, so upcoming auctions
  were empty and held ones stale (#1305).
- **`GqlCoinQuote.tvl` and `tvlHistory` are nullable.** A coin with no
  DefiLlama protocol returns `null` with no error, and each selected field
  counts toward query complexity (#1286). One request may fetch
  `tvlHistory` for at most 200 coins; past that the field is `null` with
  an error (#1313).
- **A transcript paragraph's `start` and `end` are nullable**, `null`
  where a paragraph has no timing instead of `0` (#1289).
- **EDGAR facts data points carry `start`**, `null` for instant facts
  (#1294).
- **GraphQL `priceStream` and `priceAlerts` send serde enum names**:
  `EQUITY`, `PRE_MARKET` and `CALL` where they sent `Equity`, `PreMarket`
  and `Call` (#1284).
- **A `/v2/feeds/stream` socket holds at most 32 sources.** Each
  `sec-filings` form type counts as its own source, and a subscribe past
  the cap is refused with an error (#1319).
- **The calendar returns events through the end of the last day** and
  opens on today's New York date, so today's dividends and expirations
  stay in all day (#1307).
- **`DEFAULT_INTERVAL=1M` falls back to `1d`.** It set one-minute bars;
  "1M" no longer parses (#1301).
- **More argument limits.** An EDGAR search query over 512 characters,
  a `forms` list over 128, a forex news `limit` over 250, and a
  `protocolTvl` or `protocolTvlHistory` id, `fredSeries` id,
  `commitmentsOfTraders` symbol or `quoteType` symbol over 128 characters
  answer 400 (#1337, #1360).
- **Missing data answers 404** where it answered 502: an EDGAR company
  with no employee count or proxy statement, Massive float with no
  results, a transcript that isn't listed, an unknown CoinGecko coin or
  World Bank indicator. An unknown `vs_currency` on the coin list answers
  400 (#1350, #1331, #1352, #1349).
- **Batch results use the request's spelling.** A batch answered from a
  cache filled by `aapl` labelled `AAPL` results and errors `aapl`; each
  request now gets its own spelling back (#1363).
- **GraphQL `risk`'s `interval` defaults to `1d`** (#1340).
- Crypto quotes report the base ticker as `symbol`, and forex quotes from
  Massive and Alpha Vantage price at the bid-ask midpoint (#1287, #1257).
- `symbols=` or `symbols=,` on a REST batch answers an empty result with
  no errors, where it listed an error for `""` (#1341).
- Sockets and GraphQL subscriptions stay open while the server has
  nothing subscribed, and a feed upstream that fails is replaced on the
  next subscribe, carrying the sources other clients still hold (#1347).

### Fixed

- `treasuryYields` without a year keeps working in the new year, and House
  trades no longer fail before the Clerk posts the new archive (#1302,
  #1236).
- REST batch dividends keep their data when `fields` names a dividend
  field such as `amount` (#1311).
- A calendar with failed symbols and a chart whose requested events failed
  are not cached (#1292, #1278). Forex, commodity and futures quotes use
  the 10 and 60 second quote TTLs where they could be an hour old (#1245),
  and the latest transcript expires after a day (#1244).
- Market holidays and status ignore `from` and `to` as documented, where
  a call without dates returned only next week's holidays (#1229).
- `Accept-Language` ties go to the first listed language, and `q=0`
  refuses a language (#1275).
- `/v2/stream` and GraphQL streams match symbols case-insensitively
  (#1225). A socket that reuses a running operation id is closed with 4409
  (#1226), reused ids stay counted against the operation cap (#1276), and
  the subscribed-symbols gauge totals every live socket (#1280).
- A stream or feeds socket that closes mid-command, and a GraphQL feed
  subscription that ends early, release every symbol and source they
  counted, and a feeds socket can unsubscribe only sources it holds
  (#1279, #1320, #1224).
- The crypto and forex news docs say they fall back to GDELT without an
  FMP key (#1317).
- A search or lookup with a line break or other control character works
  on REST and MCP, where it answered a GraphQL parse error (#1361).
- Market status is cached for 10 seconds while the market is open and 60
  while closed, where it could read closed for 10 minutes after the open
  (#1362).
- The market calendar's default window opens on today's New York date,
  for dated calendars (#1328) and for holidays (#1355).
- Sector history's OpenAPI entry lists the query parameters it reads
  (#1339).
- The library fixes in the root changelog reach the matching routes.

## [4.0.0-rc.2] - 2026-12-21

Field names and types follow the library's rc.2 models, and the API stops
dropping fields it fetched. Clients that read a CIK, a TTM ratio or the
company profile's market cap must update; none are aliased.

### Changed

- **CIKs are integers.** `cik` on company profiles, listings, symbol
  details and index constituents, and `ciks` on EDGAR search hits, are
  numbers without zero padding (`320193`, not `"0000320193"`). GraphQL
  `cik` and `ciks` are `Int` (#1177).
- **`companyProfile.marketCapitalization` is `marketCap`**, the name every
  other response uses (#1178).
- **Five TTM ratio keys are renamed:** `priceEarningsRatio`,
  `priceToFreeCashFlowsRatio`, `debtRatio`, `debtEquityRatio` and
  `interestCoverage` are `priceToEarningsRatio`, `priceToFreeCashFlowRatio`,
  `debtToAssetsRatio`, `debtToEquityRatio` and `interestCoverageRatio`
  (#1180).
- **A similar symbol's `score` can be null.** FMP and Massive don't score
  peers and sent `0.0`; Yahoo still fills it (#1172).
- **A press-release `limit` above 50 is rejected**, with a 400 on REST and
  a validation error on GraphQL. Each EDGAR release costs two SEC requests
  (#1193).
- **REST and GraphQL share defaults.** REST batch recommendations return 5
  similar symbols per symbol where they returned 10, GraphQL `search`
  returns 10 quotes where it returned 6, and GraphQL `indicators` defaults
  to `1d` over `1y` like REST. Pass `limit` or `quotes` to keep the old
  count (#1175).
- **Every field that fetches from a provider counts toward query
  complexity.** Root fields such as `commodity`, `forex`, `search` and
  `news`, each fetching field under `ticker`, and each `feeds` source cost
  one upstream fetch. A query that aliases about 180 of them is rejected as
  too complex (#1154, #1170).

### Added

- `GqlQuote` and the REST quote routes return `averageVolume10d`,
  `averageDailyVolume10d`, `averageDailyVolume3m`, `priceToSalesTtm`,
  `totalCash`, `totalCashPerShare`, `ebitda`, `addressLine1` and
  `messageBoardId`, which the library quote carried and the API dropped
  (#1153).
- Charts requested with `events=true` or `patterns=true` return
  `dividends`, `splits`, `capitalGains` and `patterns`, on REST and as
  `GqlChart` fields. The routes fetched them and then dropped them (#1156).

### Fixed

- `feeds` returns an error when every requested source fails, where it
  answered an empty list that was cached as no news (#1200).
- A provider with a rejected API key fails startup at once instead of
  after three build attempts (#1201).
- Chart events for a `start` and `end` window are only those inside it,
  where every event since listing came back (#1192).
- A one-symbol batch financials request no longer shares a cache key with
  the single-symbol request, which with Redis on answered a 500 or an empty
  map (#1131).
- The OpenAPI spec types a nested list such as `candles` as a bare array or
  the `{items, pageInfo}` envelope, what REST sends, where it typed the
  GraphQL connection. The generated Python client raised `TypeError` on a
  plain `get_chart` (#1124).
- `format=pretty` shows a value that came only as a raw number as text,
  where it returned `null` (#1157).
- The library fixes in the root changelog reach the matching routes:
  backtest fills and warmup, indicator readings, and the Massive, EDGAR,
  Alpha Vantage, FRED, Kraken, Wikipedia, congress and calendar data.

## [4.0.0-rc.1] - 2026-12-18

Response units and names follow the library's 4.0 rules: `pct` and `percent`
fields are percent points, backtest outputs are fractions, volumes are
floats, and statement metrics use one snake_case vocabulary. Clients that
read the renamed fields must update; none are aliased.

### Changed

- **Statement metric keys are snake_case.** `/v2/financials` and the
  GraphQL statement fields return `total_revenue` where they returned
  `TotalRevenue`, `totalRevenue` or `revenue`, the same for every provider.
  The `metrics` filter matches exactly, so
  `?metrics=TotalRevenue,NetIncome` becomes `?metrics=total_revenue,net_income`.
  Cached statements are keyed `financials-v2`, so none are served under the
  old names after a deploy (#784).
- **Backtest result keys are fractions and renamed.** `totalReturnPct`,
  `annualizedReturnPct`, `avgTradeReturnPct`, `avgWinPct`, `avgLossPct` and
  `returnPct` are `totalReturn`, `annualizedReturn`, `avgTradeReturn`,
  `avgWinReturn`, `avgLossReturn` and `netReturn`, and their values are 100
  times smaller (`16.52` is now `0.1652`). `maxDrawdownPct`, `drawdownPct`
  and `timeInMarketPct` are `maxDrawdown`, `drawdown` and `timeInMarket`
  with the same values (#741).
- **Backtest request parameters are renamed** with no aliases, on REST,
  GraphQL and MCP: `commission_pct`, `slippage_pct`,
  `maintenance_margin_pct`, `stop_loss_pct` and `take_profit_pct` become
  `*_rate`, and `position_size_pct` becomes `position_size_fraction`
  (camelCase on GraphQL). Values are unchanged (#914).
- **Percent fields from Yahoo's `quoteSummary` are percent points.**
  Earnings history `surprisePercent`, institution and fund `heldPercent` and
  `changePercent`, major holders, key statistics `heldPercent*` and
  `shortPercentOfFloat`, net share purchase activity, top holdings, and
  fund and equity performance returns no longer arrive as fractions. The
  earnings surprise from the Yahoo provider is percent points too (#904,
  #747).
- **The 52-week change fields are `fiftyTwoWeekChangePercent` and
  `sp500FiftyTwoWeekChangePercent`**, in percent points. On REST quotes and
  key statistics they were `52WeekChange` and `SandP52WeekChange`, and on
  GraphQL `GqlQuote` `week52Change` and `sandP52WeekChange`. Screener
  quotes keep `fiftyTwoWeekChange` (#904).
- **Candle, quote, option and futures volume is a float.** REST returns
  `1234.0` where it returned `1234`, and the GraphQL `volume` fields are
  `Float` where they were `Int`. Open interest and bid/ask sizes follow
  (#808, #904).
- **Quote, profile, search and screener keys drop Yahoo's casing.**
  `averageDailyVolume10Day` and `averageDailyVolume3Month` are
  `averageDailyVolume10d` and `averageDailyVolume3m`, `averageVolume10days`
  is `averageVolume10d`, `priceToSalesTrailing12Months` is
  `priceToSalesTtm`, `gmtOffSetMilliseconds` is `gmtOffsetMs`,
  `firstTradeDateEpochUtc` is `firstTradeDate`, `sectorDisp`,
  `industryDisp`, `exchDisp` and `typeDisp` end in `Display`, `address1`
  to `address3` are `addressLine1` to `addressLine3`, `epochGradeDate` is
  `gradeDate`, and the EPS revision counts are `upLast7d`, `upLast30d`,
  `downLast7d`, `downLast30d` and `downLast90d`. GraphQL fields change the
  same way (#957).
- **`quoteType` is spelled one way everywhere.** `/v2/lookup` returns
  `EQUITY` where it returned `equity`, and `/v2/stream` sends `MUTUALFUND`,
  `MONEYMARKET`, `ALTSYMBOL` and `ECNQUOTE` where it sent the underscored
  forms. A `quoteType` or `marketState` the server does not know is
  `UNKNOWN`, and an unknown `recommendationKey` is `unknown` (#960).
- **`/v2/fred/treasury-yields`** returns `YYYY-MM-DD` dates oldest first.
  GraphQL stays newest first (#759).
- The `/v2/stream` price and alert fields are doubles in the AsyncAPI spec
  (#740).
- **Alert events drop `symbol`, `price`, `changePercent` and `time`**, on
  `/v2/stream` and GraphQL `GqlAlertEvent`. Read them from `update`, the
  triggering price tick (#740).

- **Stream messages follow the library's stream models.** On
  `/v2/stream`, `id` is `symbol`, `time` is `timestampMs`, `expireDate` is
  `expiration` and `optionsType` is `optionType`. `expiration`,
  `strikePrice` and `underlyingSymbol` are left out when absent instead of
  being `0` or `""`, volumes and sizes are floats, and `miniOption` is a
  boolean. GraphQL `GqlPriceUpdate` changes the same way, and
  `GqlCotObservation` open interest and positions are `Float` (#924).
- **Absent stream fields are omitted.** `currency`, `exchange`,
  `shortName`, `fromCurrency`, `lastMarket` and `openInterest` are left out
  of `/v2/stream` messages when the feed does not send them, and are
  nullable on `GqlPriceUpdate`. A zero `openInterest` is still sent on
  option ticks (#951).
- **Request limits.** A batch of symbols, a subscription set or an alert
  set over 100 is rejected. A WebSocket message over 64 KiB closes the
  socket, a client may hold 10 sockets with 10 operations each, and an
  idle socket closes after 90 seconds. Each `/graphql/ws` operation and
  stream command counts against `RATE_LIMIT_PER_MINUTE`. GraphQL
  complexity is capped at 2,000, about 200 symbols, and a free-text
  argument over 128 characters is rejected. An IPv6 /64 shares one rate
  bucket (#1086).
- A provider's authentication or entitlement failure answers 502 where
  it answered 401 or 403; those codes now refer only to the caller's own
  credentials. An unknown `region`, treasury `securityType` or feed
  `formType` is rejected where it was ignored (#1086).
- On `/v2/stream`, `strikePrice` is `strike`, `vol24hr` is `volume24h`
  and `volAllCurrencies` is `volumeAllCurrencies`. `marketHours`, `change`,
  `changePercent`, the day and bid and ask fields, `priceHint`, the volume,
  supply and market cap fields, `optionType` and `miniOption` are left out
  when the feed does not send them, where they were `0`, `false` or
  `CALL`, and are nullable on `GqlPriceUpdate`. Price alerts no longer
  fire on a tick with no price (#1079).
- **GraphQL `timestampMs` is `EpochMillis`**, a 64-bit scalar serialized
  as a JSON number, where it was `Int` (#951).
- **`fiveYearAvgDividendYield` is a fraction** like `dividendYield`: `0.46`
  becomes `0.0046` (#949).
- **Error messages name providers by id** (`fred`, not `FRED`). Status
  codes and GraphQL error codes are unchanged (#926).
- **Crypto keys follow the library.** On `/v2/crypto/coins` and the
  GraphQL coin types, `currentPrice`, `priceChangePercentage24H` and
  `totalVolume` are `price`, `changePercent24h` and `volume24h`. On
  `/v2/crypto/global`, `marketCapChangePercentage24HUsd` is
  `marketCapChangePercent24hUsd` (#988).
- **Treasury auction keys are spelled out.** `intRate` and `offeringAmt`
  are `interestRate` and `offeringAmount`. `securityType` still takes a
  comma-separated list, and a value that is not a security type is a 400
  (#988).
- **Polygon.io is named Massive.** The provider id in responses is
  `massive`, and a `provider` parameter accepts `massive` or `polygon`.
  The server reads `MASSIVE_API_KEY`, then `POLYGON_API_KEY`, so a
  deployment that sets the old variable keeps working (#989).
- **Cache keys carry a format segment** (`v2:f7:`), so entries written by a
  3.x server are never read after a deploy (#991, #1028, #1058, #1062).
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
  `/v2/gdelt/news/{symbol}` and GraphQL `GqlNews` (#1058).
- On `POST /v2/screeners/custom` and GraphQL `customScreener`, `total` is
  nullable (`Int` where it was `Int!`): it is `null` when Yahoo sends no
  total, where it read `0`. `shortName` and `exchange` on a screener quote
  are nullable too. The request key stays `size` (#1059).
- `GET /v2/transcripts/{symbol}`, `/v2/transcripts/{symbol}/all` and
  GraphQL `transcript` and `transcripts` return the flat transcript that
  `/v2/earnings-transcript/{symbol}` returns: `symbol`, `quarter`, `year`,
  `date`, `title`, `url` and `text`. The `transcriptContent` and
  `transcriptMetadata` trees are gone, with `s3Url`, `transcriptId`,
  `eventId`, `companyId`, `version`, `isLatest`, `updated`, `eventType`,
  `transcriptType`, `numberOfSpeakers` and `speakerMapping`. GraphQL pages
  through `paragraphs`, each with `speaker`, `role` and `company`; REST
  returns the whole-call `text` only, as before. `/v2/transcripts` is
  always Yahoo and `/v2/earnings-transcript` is provider-routed.
  `/v2/earnings-transcript/{symbol}` and `earningsTranscript` gain `title`
  and `url` (#1062).
- A date argument that is not a valid date is a 400: `asOf` on
  `fredSeries` and `/v2/fred/series/{id}`, `startDate` and `endDate` on
  the EDGAR search, and an options `date` that is neither a date nor a
  valid timestamp. A blank value still means the argument was not given
  (#1061).
- EDGAR `filingDate` and `reportDate` are nullable in GraphQL and are
  `null` in REST output where they were `""`. EDGAR leaves the report
  date blank for many form types (#1063).
- `from` and `to` on the market calendar that are not dates are a 400. A
  blank value keeps its default (#1064).
- Option expirations are `YYYY-MM-DD` strings: `expirationDates`,
  `expirationDate` and a contract's `expiration` read `"2026-07-20"` where
  they read `1784505600`. The `date` argument on `/v2/options`, GraphQL
  `options` and `optionsBatch` takes the same string and still accepts
  epoch seconds sent as a string, so a GraphQL `Int` literal must be
  quoted. `contractSize` is removed, and so are the six always-null
  statement-history fields on GraphQL quotes (#1084).
- An EDGAR filing's `size`, `primaryDocument` and `primaryDocDescription`
  are nullable. A CIK is a
  JSON number where it was a string, and GraphQL
  `GqlEdgarSubmissions.cik` and `GqlExecutiveCompensation.cik` are `Int`
  where they were `String`. GraphQL `edgarSearch` rejects a `size`
  outside 1 to 100, and the 10-K sections are keyed `risk_factors` and
  `mdna` where they were `item_1a` and `item_7` (#1080, #1094).
- Fields that held a date-time string are epoch seconds: a press
  release's `publishedAt` replaces `date`, a market time's `open`, `close`
  and `time` are numbers, sector and industry research `reportDate` is a
  number, and GraphQL `GqlResearchReport.reportDate` is an `Int` of
  seconds where it was `EpochMillis`. A market calendar entry gains `time`
  (#1080).
- News items' `source` and `image` are nullable, and the `time` string is
  gone; read `publishedAt`, an integer of epoch seconds (#956, #1080).
- `marketSummary` `regularMarketTime` is a number of epoch seconds where it
  was a `{raw, fmt}` object, and `spark` is removed. Search quotes drop
  `isYahooFinance`, `dispSecIndFlag` and `score`. A listing's or symbol
  detail's `delistedUtc` string is `delistedAt`, a number of epoch seconds
  (#1102).
- Backtest metrics `annualizedReturn`, `winRate`, `avgTradeReturn`,
  `avgWinReturn`, `avgLossReturn`, the three duration averages,
  `largestWin`, `largestLoss` and `expectancy` are nullable, and the
  ratios are `null` where they were `0.0` for a run with no defined
  value. A backtest whose dividend fetch fails runs without dividends and
  records it in `diagnostics` (#1101).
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
- Backtest metrics read `martinRatio` where they read `serenityRatio`, and
  backtest and risk responses read `ulcerIndexPercent` where they read
  `ulcerIndex`. Backtest metrics gain `annualizedVolatility` and
  `payoffRatio`. A backtest annualizes on the charted symbol's calendar,
  8760 hourly bars a year for crypto and 6240 for forex, and its
  benchmark figures are total-return (#1109).

### Fixed

- `/v2/quotes` escapes its symbol list before it builds the query, and the
  Redis connect log no longer prints the connection URL (#1074).
- The feeds stream answers a bad request with an error reply instead of
  closing (#776).
- Batch cache keys ignore symbol case (#788).
- Rate-limit bucket eviction no longer scans every entry (#902).
- An unrecognised `format` value answers 400 where it fell back to raw, a
  malformed custom screener body answers 400 where it answered 422, and a
  server-side shape failure answers 500 where it answered 400. Unknown
  routes and methods answer with the JSON error body (#1033).

## [3.4.0] - 2026-11-18

A data-quality pass across the REST routes: batch quotes are fully populated,
change percent is in percent everywhere, errors carry the right status and a
JSON body, and RSI matches TA-Lib.

### Added

- **`RATE_LIMIT_TRUST_FORWARDED_FOR`** keys the rate limiter on the rightmost
  `X-Forwarded-For` address, so clients behind a reverse proxy get a budget
  each instead of sharing the proxy's (#630). Off by default, because a
  server exposed directly must not trust a header any caller can set.

### Changed

- **Change percent is in percent.** Clients that multiplied these by 100
  must stop (#634):

  | Field | Before | After |
  |---|---|---|
  | `/v2/quote/{symbol}` `regularMarketChangePercent`, `preMarketChangePercent`, `postMarketChangePercent` | `0.0039` | `0.39` |
  | `/v2/futures/{symbol}`, `/v2/commodities/{symbol}` `changePercent` | `-0.0042` | `-0.42` |
  | `/v2/sectors/{sector}`, `/v2/industries/{industry}` change fields | `-0.0040` | `-0.40` |
  | `/v2/sector-performance` `changePercent` | `0.0211` | `2.11` |

  The matching GraphQL fields change the same way.
- **RSI values change.** RSI and stochastic RSI on the indicators routes
  use Wilder's smoothing and now match TA-Lib and TradingView (#644). The
  same period reacts about half as fast as before.
- **Upstream timeouts answer 504 and other transport failures 502**, where
  they answered 408 or 500, and the message names only the upstream host
  (#633). A malformed filing accession number is rejected as an invalid
  parameter before any request, where it answered 401.
- **Request validation errors are JSON.** A bad query, path or body value
  returns the `{"error", "status"}` shape every other error uses, with the
  same status and message as before (#629).
- **`/v2/sector-performance/history`** items carry `sector`, `exchange` and
  `changePercent`. They were five fields that were always null (#628).
- **`/v2/market-calendar?kind=economic`** without dates returns the coming
  week (#628).
- A missing formatted value serialises as `null` instead of `{}` (#634).
- The bundled Caddy config compresses `application/json` responses with zstd
  or gzip for clients that ask for it (#596).

### Fixed

- `/v2/quotes` fills every field Yahoo's batch endpoint sends, where about
  150 of 155 were null, and returns quotes in the order requested (#635).
- A batch response that carries per-symbol `errors` is no longer cached, so
  one transient upstream failure is not served for the whole TTL (#606).
- `/v2/search` returns company names again (#628).
- The split calendar returns each split once. A six-week window came back as
  905 rows for 71 splits (#628).
- Calendar ex-dividend and payment `amount` and options-expiration
  `contractCount` are populated (#607).
- `/v2/crypto/coins` honours `vs_currency`, and `fields` on the screener
  routes selects quote fields (#632).
- The custom screener returns `marketCap`, `averageDailyVolume3Month` and
  the company name, and a screener Yahoo rejects is a 400, not a 500 (#594).
- Batch dividends, splits and capital-gains routes report each symbol's
  fetch error instead of "No events data available" (#594).
- `/v2/short-volume/{symbol}` returns whole share counts (#631).
- An unknown symbol is named in the error instead of `unknown`, and
  `/v2/price-target-summary` no longer names one provider as both supporting
  and not supporting the operation (#633).

### Security

- The crypto handlers escape the currency value before placing it in their
  GraphQL query, as every other handler already did (#632).
- Both Docker images rebuild their runtime stage on every build, so
  `apt-get upgrade` picks up current Debian packages. The cached layer had
  kept `libapt-pkg6.0` and `libsasl2-modules-db` at versions Trivy flags
  (CVE-2026-109518, CVE-2026-107161) (#605).
- Bumped `quinn-udp` 0.5.15 → 0.5.16 (RUSTSEC-2026-0538) (#642).

## [3.3.1] - 2026-11-07

Building the provider routing at startup no longer contacts Yahoo, and `zstd`
leaves the build.

### Changed

- **The Yahoo handshake moved to the first request that needs it.** Building
  the provider routing at startup no longer performs it, and the first Yahoo
  request carries its latency instead.
- **`/v2/stream` verifies Yahoo's WebSocket against the OS certificate
  store**, the one HTTP requests already used. Both Docker images install
  `ca-certificates`.
- Dropped `tower-http`'s `compression-full` feature. No layer ever used it,
  so responses are unchanged.

### Security

- Bumped `rustls-webpki` 0.103.15 → 0.103.16 (RUSTSEC-2026-0382) and removed
  `webpki-roots` (RUSTSEC-2026-0381) (#562).
- Moved `zstd` 0.13.3 → 0.14.3 (RUSTSEC-2026-0391, RUSTSEC-2026-0398,
  RUSTSEC-2026-0403, RUSTSEC-2026-0410, and the `zstd-safe` advisories
  RUSTSEC-2026-0395 through RUSTSEC-2026-0406) (#569), then removed it with
  `compression-full` (#571). No request path ever reached it.

## [3.3.0] - 2026-10-19

Protocol TVL answers for every DefiLlama protocol, not only the ones that also
have a CoinGecko coin, and market-calendar earnings carry Nasdaq's full row.

### Added

- **`protocolTvl` and `protocolTvlHistory`** root fields return a DeFi
  protocol's TVL by DefiLlama slug without needing a CoinGecko coin by the
  same id. `cryptoCoin { tvl }` and `cryptoCoin { tvlHistory }` still work.
- **Earnings calendar fields**: market-calendar earnings entries (and
  `GET /v2/market-calendar`) gain `company`, `estimateCount`,
  `surprisePercent`, `previousEps`, `previousReportDate` and `marketCap`.

### Changed

- The `debian` base image in `server/Dockerfile` was bumped to a current
  digest. Routine refresh; no CVE fix is claimed.

### Fixed

- **`GET /v2/crypto/coins/{id}/tvl` and `/tvl-history` no longer 404 for
  protocols CoinGecko doesn't list** (`spark`, `phase`). Both went through
  `cryptoCoin`, which fetched a CoinGecko quote first, so every TVL call also
  spent CoinGecko quota.
- **`/tvl` no longer times out.** It read the protocol's full TVL history
  (10.8 MB for `aave`) and could hit the 45-second limit. It now reads
  DefiLlama's shared protocol list.
- **Group totals match DefiLlama.** Spark reads 6.85B instead of 9.50B, and
  Uniswap's 1-day change no longer reads +53.6% because one sub-protocol had
  no prior-day value.

### Security

- Bumped `rustls` 0.23.45 → 0.23.46 (RUSTSEC-2026-0346, RUSTSEC-2026-0347,
  RUSTSEC-2026-0348, RUSTSEC-2026-0349), which every outbound HTTPS and
  WebSocket connection uses.

## [3.2.0] - 2026-10-02

Company profiles and listings carry the identifiers the new FMP and Polygon
ingestion paths return, and a misconfigured provider no longer takes the
server down at startup.

### Added

- **Company profile identifiers** — `companyProfile` (and
  `GET /v2/company-profile/{symbol}`) now returns `isin`, `cusip`, `cik`, `ipoDate`,
  `active`, the `isEtf`/`isAdr`/`isFund` flags and `providerId`. It is served
  by whichever fundamentals provider is configured, so FMP now answers it
  alongside Alpha Vantage.
- **Symbol details lifecycle** — `symbolDetails` (and
  `GET /v2/symbol-details/{symbol}`) gains `active`,
  `delistedUtc`, `compositeFigi`, `shareClassFigi` and `providerId`.
- **Symbol matches** carry `ipoDate` and `delistedDate`, so delisted listing
  status results say when each symbol listed and left.

### Changed

- **Plan refusals answer 403.** A provider refusal naming the plan or
  entitlement (`NotEntitled`) maps to `FORBIDDEN`/403, separate from an
  invalid key.
- The `rust` and `debian` base images in `server/Dockerfile` were bumped to
  current digests. Routine refreshes; no CVE fix is claimed.

### Fixed

- **A blank provider key no longer panics at startup.** An environment
  variable that was set but empty (a blank GitHub Actions secret, for example)
  still counted as configured, so FRED was routed with no client. This is what
  stopped the nightly probe from reaching any endpoint after 3.1.0.
- **Configuration errors are not retried.** `ProviderNotConfigured` and other
  non-retriable errors return straight away instead of after the retry
  backoff and its misleading warnings.

### Security

- Bumped `rustls` 0.23.43 → 0.23.45 (RUSTSEC-2026-0285: TLS 1.3 handshake
  messages incorrectly accepted across encryption level boundaries, medium
  severity), which every outbound HTTPS and WebSocket connection uses.

## [3.1.0] - 2026-09-12

Treasury auctions reach the wire, and a nightly probe run that had been
failing silently since 3.0.0 is now believed. Four of the six failures it
reported were real server defects; this release fixes them.

### Added

- **Treasury auction routes** — `GET /v2/treasury/auctions` and
  `GET /v2/treasury/auctions/upcoming`, with matching GraphQL fields on the
  metadata root. Both keyless via FiscalData.

### Changed

- **Indicators default range is now 1 year**, up from 1 month. The
  200-period indicators need roughly 200 candles and a month of daily candles
  is 21, so the old default left 20 of the 57 indicators null in a response
  that looked complete. Callers passing an explicit `range` are unaffected.
- The `rust` and `debian` base images in `server/Dockerfile` were bumped to
  current digests. Routine refreshes; no CVE fix is claimed.

### Fixed

- **A failed Yahoo handshake no longer discards every route.** Provider
  construction answered a handshake failure by dropping the whole route
  table and logging a warning, so the deployed MCP server reported that
  Yahoo does not support Treasury auctions while the same query over GraphQL
  worked.
- **An unconfigured provider answers 501, not 400.** `ProviderNotConfigured`
  maps to `NOT_SUPPORTED`/501 rather than being reported as a malformed
  request.
- **Keyless transport timeouts answer 408, not 500.** Providers that
  withhold the request URL surface their timeouts as `HttpError`, which fell
  through to a generic internal error; those are now classified as
  `TIMEOUT`/408.
- **The nightly probe can fail.** `cargo soothfast spec probe` was piped
  through `tee`, which swallowed its exit code and left every run green, so
  two Treasury auction probes had been failing unnoticed since they were
  added. The probe assertion `[]#len >= 1` was itself malformed — it descends
  into the array and asks each element for a length — as were two others of
  the same shape. The workflow also had no step that writes `probes.lock`
  despite being documented as owning it.

### Security

- No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
  were fixed in the server or its direct dependencies in this release.

## [3.0.0] - 2026-08-30

Every operation the library gained this cycle reaches the wire: strategy
backtesting gets its first HTTP surface, and the keyless-provider wave —
forex, DeFi TVL, congressional trades, fails-to-deliver, short volume, COT,
GDELT news, and the EDGAR-derived fundamentals — lands as new REST routes and
GraphQL fields. Rate limiting is now per client IP, and a nightly data-quality
probe gate watches field population on every route.

### Added

- **Strategy backtesting over REST and GraphQL** — `POST /v2/backtest/{symbol}`
  and a `backtest` root field expose the engine, optimizer, and walk-forward
  machinery that previously had no HTTP surface. REST and GraphQL share
  `GqlBacktestParams` so the two surfaces cannot drift on which knobs they
  accept; the equity curve and trade log paginate independently through the
  shared `Connection` plumbing.
- **Keyless-provider routes** — `GET /v2/forex/{base}/{quote}`,
  `/v2/forex/news`, `/v2/gdelt/news/{symbol}`, `/v2/cftc/cot/{symbol}`,
  `/v2/filings/{symbol}/congressional-trades`,
  `/v2/filings/{symbol}/fails-to-deliver`, `/v2/filings/{symbol}/sections`,
  `/v2/filings/{symbol}/risk-factors`, `/v2/crypto/trending`,
  `/v2/crypto/global`, `/v2/crypto/search`, `/v2/crypto/coins/{id}/tvl`
  (+`/tvl-history`), `/v2/crypto/news`, `/v2/market-calendar`,
  `/v2/commodities/{symbol}`, `/v2/futures/{symbol}`,
  `/v2/index-constituents/{symbol}`, `/v2/indices/{symbol}/constituent-changes`,
  `/v2/sector-pe`, `/v2/sector-performance` (+`/history`),
  `/v2/symbol-details/{symbol}`, `/v2/company-profile/{symbol}`,
  `/v2/etf-profile/{symbol}`, `/v2/earnings-surprises/{symbol}`,
  `/v2/earnings-transcript/{symbol}`, and `/v2/press-releases/{symbol}`,
  each with a matching GraphQL field.
- **Six ticker fundamentals bridged** — `/v2/short-volume/{symbol}`,
  `/v2/grading-actions/{symbol}`, `/v2/executive-compensation/{symbol}`,
  `/v2/price-target-consensus/{symbol}` (+ summary), `/v2/rating-consensus/{symbol}`,
  `/v2/key-metrics-ttm/{symbol}`, and `/v2/ratios-ttm/{symbol}` — these
  existed on `Ticker` but reached no published surface, so FINRA's keyless
  short volume was routed but unreachable. Field selection is validated
  against the shared allow-lists so REST and MCP cannot diverge.
- **Remaining operations folded into existing surfaces** — `tvl`/`tvlHistory`
  hang off `cryptoCoin`, `asOf` (ALFRED vintage) is an argument on
  `fredSeries`, and `symbolDetails`, `listingStatus`, `constituentChanges`,
  and `sectorPerformanceHistory` sit beside the fields they extend.
- **Data-quality probe gate** — `server/probes.toml` declares a probe per
  REST route (94 total) and `probes.lock` records accepted field population;
  a nightly workflow (`io-probe.yml`) fires them against a release build and
  files an issue on regression, catching the
  200-with-silently-null-fields class of failure that no schema check sees.

### Changed

- **Full capability routing** (`route_table()` in `server/src/lib.rs`) — all
  14 routable capabilities now have provider fallback chains with keyless
  floors (previously only 5 were wired past Yahoo): `FOREX` falls through
  FMP → Alpha Vantage → Frankfurter, `CRYPTO` through FMP → CoinGecko →
  Binance → Kraken, `FUNDAMENTALS` always has a Yahoo floor, and keyed
  providers are appended only when their env var is set. Extracted into a
  pure, unit-tested function per key-configuration case.
- **The server image drops the headless-Chromium stack** — the Senate eFD
  adapter cannot pass Akamai bot protection from a cloud IP, so the hosted
  server builds without `senatetrades` and serves House-only congressional
  trades; endpoint descriptions say so. Eight unused dependencies dropped
  and tokio/reqwest features narrowed alongside.

### Fixed

- **Rate limiting is per client IP** instead of a single global token bucket,
  so one heavy client can no longer exhaust the public server's limit for
  everyone. Buckets live in a bounded map with LRU/idle eviction so memory
  stays capped under load.
- **Dropped or null fields in quote, chart, options, transcripts, and risk**
  — ten places where fields came back null or wrong despite upstream data:
  serde key mismatches stacked across the library and Gql layers
  (`forwardPE`, `52WeekChange`), chart meta hand-copied at three call sites,
  options fields hardcoded to `None`, a singular transcripts route that
  always returned 400, and GraphQL schema drift after risk/indicator
  additions. Verified live against a rebuilt release server.
- Two crypto valid-field names used the wrong camelCase (`change1DPercent`,
  not `change1dPercent`), so both were rejected as unknown fields; a test
  now compares every valid-fields constant against `schema.graphql`.
- String arguments in generated GraphQL are quoted; an unquoted value parsed
  as an enum, so every affected bridged query was rejected before reaching a
  resolver.

## [2.8.0] - 2026-07-10

Every REST and MCP data endpoint is now bridged through one typed GraphQL
schema, bringing consistent field selection and Relay-style pagination to
both transports, plus a new financial event calendar endpoint, WebSocket
feed streaming, and deeper production metrics. Includes breaking REST query
param renames (snake_case → camelCase) — see Changed below.

### Added

- **Financial event calendar** — `GET /v2/calendar?symbols=&range=` aggregates
  upcoming earnings, ex-dividend/dividend-payment dates, and standard monthly
  options expirations across one or more symbols into a single time-sorted
  list; with the `fred` feature, market-wide economic releases (CPI, NFP, GDP,
  …) are appended. Cached, GraphQL-bridged, and documented in `openapi.yaml`.
- **WebSocket streaming of RSS/Atom feed entries** (`server/src/handlers/feeds_stream.rs`),
  built on the library's new `NewsStream` primitive — mirrors the existing
  price-stream WS pattern but for pull-only feed polling, deduplicated by URL.
- **Relay-style cursor pagination** (`server/src/graphql/pagination.rs`) for
  every list-returning GraphQL field. Opt-in and backward compatible on REST
  (`limit`/`cursor` query params; omitted = full unpaginated response, the
  prior behavior); MCP always paginates to protect LLM context windows.
- **Deeper Prometheus metrics** (`server/src/metrics.rs`) — GraphQL execution
  counters/latency split by source (`http` vs `rest_bridge`), a
  `cache_backend_connected` 0/1 gauge exposing the previously-silent Redis
  fallback mode, `cache_errors_total{get|set}` for real Redis command failures
  (distinct from misses), and `stream_subscriptions_active`/
  `feed_subscriptions_active` hub gauges. Part of the production-monitoring
  overhaul (#222).

### Changed

- **Every REST and MCP data endpoint now routes through one typed GraphQL
  schema** (`server/src/graphql/`) instead of each transport hand-rolling its
  own response shaping. REST requests are bridged via the new
  `server/src/handlers/gql_bridge.rs`; MCP tools bridge to the same
  in-process schema (`finance-query-mcp/src/tools/gql.rs`) so both transports
  share identical field-selection and pagination behavior.
- **`fields` query param + `VALID_FIELDS` allow-lists** (`server/src/graphql/fields.rs`)
  bring GraphQL-style field selection to REST and MCP — comma-separated,
  exact-match-only field names validated against typed allow-lists per
  domain type (injection-safe), so callers can trim response payloads
  without a GraphQL client.
- **`server/src/main.rs` split** from a single 3500+ line file into `lib.rs`
  plus focused `handlers/<domain>.rs` modules (one per REST domain: quote,
  chart, financials, options, holders, analysis, edgar, calendar, screener,
  search, market, crypto, fred, feeds, indicators, risk, sector, transcripts,
  news, metadata, system, stream, feeds_stream) — no functional change to
  any individual route, but each handler is now independently readable and
  testable.
- **RSS/Atom feeds bridged through GraphQL**, retiring the old `apply_transforms`
  post-processing path in favor of the shared field-selection/pagination
  mechanism used by every other domain.
- **Four REST query params renamed snake_case → camelCase** to match
  GraphQL's existing convention (Rust field names unchanged): `start_date` →
  `startDate`, `end_date` → `endDate`, `vs_currency` → `vsCurrency`,
  `form_type` → `formType`. WebSocket commands were standardized the same
  way via `#[serde(rename_all = "camelCase")]`. **Breaking**: callers using
  the old snake_case params (EDGAR submissions date range, crypto quote
  currency, feeds form-type filter) must update to camelCase.
- Docker builds for both `server` and `finance-query-mcp` now use BuildKit
  cache mounts (`--mount=type=cache`) for the Cargo registry and target dir,
  so a trivial `Cargo.lock` churn (e.g. an internal workspace-member bump)
  no longer busts the compiled-dependency cache — notably preserving the
  from-source CTranslate2 build used by `translation-offline`, by far the
  most expensive part of the image build.
- **Rate limiter reimplemented without `governor`** — `server/src/rate_limit.rs`
  now uses a small hand-rolled token bucket behind a `Mutex` instead of the
  `governor` crate (50 transitive crates for machinery — keyed/multi-tenant
  limiting — this server never used). Still one shared, global, non-keyed
  bucket; observable rate-limiting behavior (burst capacity, refill rate,
  `429` + `Retry-After`) is unchanged.
- **Production images temporarily build with `translation` instead of
  `translation-offline`** (`deploy.yml`, `docker-compose.prod.yml`) — the
  current VPS only has 2 CPUs and can't spare the headroom CTranslate2
  inference needs, so the deployed server falls back to dictionary-tier-only
  translation until the VPS is upsized; `finance-query-v2`'s CPU limit is
  capped at 2.0 (was 6.0) to match. No code change — `translation-offline`
  remains fully supported for self-hosted deployments with adequate CPU.
- Removing `governor` also drops its transitive dependency weight from the
  server's build; no functional change beyond the rate limiter rewrite above.

### Fixed

- **Debug-build stack overflow** in the holders/analysis GraphQL resolvers,
  caused by a multi-branch async closure; split into monomorphic per-type
  service functions (`server/src/services/holders.rs`, `services/analysis.rs`).
- Data-completeness gaps surfaced while auditing the new GraphQL schema
  against production: missing fields on the chart/news/market-summary/EDGAR
  submissions GraphQL types, an options-parsing correctness bug, and
  discovery/lookup enrichment gaps — all now match the REST responses they
  were bridged from.

### Security

- Bumped `anyhow` 1.0.102 → 1.0.103 (RUSTSEC-2026-0190, unsoundness in
  `Error::downcast_mut()`), and, when built with `translation-offline`,
  `cxx` 1.0.194 → 1.0.197 (RUSTSEC-2026-0202, unsound) — both via a
  workspace-wide lockfile bump (see root `CHANGELOG.md`); no server code
  change.

## [2.7.1] - 2026-06-20

No server-specific code changes in this release — `server/Cargo.toml`,
`openapi.yaml`, and `asyncapi.yaml` were bumped in lockstep with the
library's version. The release's substantive changes (opt-in domain-handle
caching, `Tickers::spark()` provider routing, removal of the deprecated
`Fetch::All`) are internal to `src/` and don't change any server request or
response behavior.

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
were fixed in the server or its direct dependencies in this release.

## [2.7.0] - 2026-06-18

Bridges the library's two new offline-capable enrichment layers —
translation and sentiment scoring — into the server's request/response
surface. Both remain feature-gated and off by default at the library level,
but this build enables `sentiment` for the server and adds the `lang` query
param end-to-end.

### Added

- **`lang` query param** on quote, news (general + per-symbol), search, and
  market-summary endpoints (plus more via the OpenAPI `Lang` parameter
  ref), with `Accept-Language` header fallback when `lang` is omitted
  (`server/src/lang.rs`). The explicit query param always wins over the
  header; English, absent, and unparseable tags all resolve to no
  translation, and the resolved code feeds directly into cache keys so
  translated and untranslated responses for the same symbol are cached
  separately (`services::lang_key`, `services::translate` helpers in
  `server/src/services/mod.rs`).
- **GraphQL `lang` argument** added to `search`, `marketSummary`,
  `generalNews`, `Ticker.quote`, and `Ticker.news` resolvers
  (`server/src/graphql/query.rs`), resolving through the same
  `crate::lang::resolve_lang` path as REST (no `Accept-Language` fallback
  for GraphQL — the arg is explicit-only).
- **`sentiment` feature enabled by default in the server build**
  (`server/Cargo.toml`) — `News`/`SearchNews` articles and transcript
  paragraphs automatically gain a `sentiment` field (`Bullish`/`Neutral`/`Bearish`
  + score/confidence) on `/v2/news*`, `/v2/search`, and `/v2/transcripts*`,
  computed via the offline VADER lexicon (no API key, no model download).
- Docker image: HF model cache directory pre-created with correct
  `appuser` ownership and `HF_HOME` set, so a mounted volume persists
  downloaded translation models across deploys; `cmake`/`g++`/`make` added
  to the build stage and `libstdc++6`/`libgomp1` to the runtime stage for
  the CTranslate2-based offline translation backend.

### Changed

- **Server Docker images now build with `translation-offline` enabled**
  (`cargo build --features translation-offline`), replacing the prior
  "dictionary tier only" posture — production responses can now use the
  full local machine-translation backend, not just the built-in finance
  vocabulary dictionary.
- **NLLB-200 → opus-mt bilingual models** as the offline translation
  backend: instead of one ~600 MB multilingual model, each of ~48
  supported languages downloads its own small (~80–210 MB) opus-mt model
  lazily on first use, cached under `$HF_HOME/argos`. Cuts cold
  translation latency roughly in half and narrows the cross-language
  latency spread (measured ~40–62% faster per language on a transcript
  fixture). The `FINANCE_QUERY_TRANSLATION_MODEL` env var (NLLB-specific)
  is removed; offline language coverage drops from NLLB's ~200 languages to
  opus-mt's ~48, with unsupported targets degrading gracefully (dictionary
  tier still applies, free-form text stays English).

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
were fixed in the server or its direct dependencies in this release. The
offline translation backend downloads opus-mt models over HTTPS on first use
and caches them under `$HF_HOME`; no network call is made unless the server
is built with `translation-offline` and a non-English `lang` is requested.
Sentiment scoring is fully offline (bundled VADER lexicon) with no network
access.

## [2.6.1] - 2026-05-27

### Changed

- `services::quote::get_quote` updated for the library's `Quote<F: Format>` refactor (finance-query PR #166): the handler now explicitly requests `ticker.quote::<finance_query::format::Both>()` so `GET /v2/quote/{symbol}` keeps returning both raw and pretty-printed fields, unaffected by the library's new default format (`Raw`).

### Security

- Docker runtime image now runs `apt-get upgrade` on every build so OS-level packages (`libgnutls30`, `libkrb5support0`, `libgcrypt20`) receive available security patches regardless of the pinned base digest.
- Routine dependency maintenance via Dependabot: `axum` 0.8.7 → 0.8.9, `tower-http` 0.6.6 → 0.6.11, `redis` 1.0.2 → 1.2.1, `governor` 0.10.2 → 0.10.4, `thiserror` 2.0.17 → 2.0.18.

## [2.6.0] - 2026-05-21

The library's multi-provider `Providers`/`ProvidersBuilder` architecture landed this release (see root `CHANGELOG.md`), but the server itself was not migrated to it — it continues to run on the Yahoo-only fast path (`Ticker::new`/`Ticker::builder`). Only a small library API follow-up and Docker hardening were needed here.

### Changed

- `services::events::get_dividends` updated for the library's removal of `Ticker::dividend_analytics()`: analytics are now computed via the standalone `finance_query::DividendAnalytics::from_dividends(&dividends)` function. The `GET /v2/dividends/{symbol}` response shape (`dividends` + `analytics`) is unchanged.

### Security

- Docker build stage now installs `cargo-auditable` and builds the release binary via `cargo auditable build`, embedding its dependency manifest so a pulled image can be scanned later with `cargo audit bin`; build and runtime base images are pinned by digest (bumped going forward by Dependabot).

## [2.5.1] - 2026-05-06

Version bump only. This release's `Ticker::polygon()`/`Ticker::fmp()`/`Ticker::alphavantage()` adapter handles ([#133](https://github.com/Verdenroz/finance-query/pull/133)) are library-only additions — `server/` has no functional changes beyond the lockstepped version bump in `Cargo.toml`, `openapi.yaml`, and `asyncapi.yaml`.

## [2.5.0] - 2026-05-02

Version bump only. This release's Alpha Vantage, Polygon.io, and Financial Modeling Prep adapters ([#132](https://github.com/Verdenroz/finance-query/pull/132)) plus the `rand`/`rustls-webpki` RUSTSEC dependency fixes are entirely library-side — `server/` has no functional changes beyond the lockstepped version bump in `Cargo.toml`, `openapi.yaml`, and `asyncapi.yaml`.

## [2.4.3] - 2026-03-27

### Fixed

- `server/Dockerfile`'s dummy dependency-caching stage now stubs out `[[bench]]` targets (`indicators`, `backtesting`, `ticker`, `tickers`, `finance`, `stream`) and copies `benches/` into the build context. Cargo validates bench source paths during workspace resolution even when the benches aren't built, so the image build had started failing once those targets were declared in the root `Cargo.toml`.

## [2.4.2] - 2026-03-24

No server-specific changes in this release; version bumped in lockstep with the library.

## [2.4.1] - 2026-03-18

### Added

- **GraphQL API** (`async-graphql`): new `POST /graphql` query/mutation endpoint, `GET /graphql` interactive IDE, and a `graphql-ws` subscription endpoint for real-time price updates, running alongside the existing REST and WebSocket surfaces
  - `QueryRoot` resolvers and typed GraphQL models covering quotes, charts, market data, and news
  - `SubscriptionRoot` streams live price updates over the same connection semantics as `WS /v2/stream`
  - Query depth capped at 10 and complexity at 500 initially, then relaxed to depth 20 / complexity 2000 after real-world queries needed more headroom
  - The GraphiQL IDE replaced an earlier Apollo Sandbox/GraphQL Playground integration as the served UI at `GET /graphql`
- **`start`/`end` Unix timestamp params** on `GET /v2/chart/{symbol}` and the GraphQL `chart` field: when `start` is provided it overrides `range` and uses absolute date boundaries (`end` defaults to now); requesting `end` without `start` returns a 400
- `server/.env.template` and docs updated for the new GraphQL routes (`docs/server/graphql-api-reference.md`, `mkdocs.yml`, `Makefile` docs target)

### Changed

- **Major internal refactor**: business logic extracted out of the single `server/src/main.rs` (previously ~1550 lines) into a dedicated `server/src/services/` module (chart, quote, financials, market, search, risk, edgar, crypto, fred, feeds, news, options, holders, indicators, analysis, transcripts, events, metadata) — each service function returns `serde_json::Value`, `main.rs` now wires routes to services rather than containing the fetch/cache/serialize logic inline
- Default `RATE_LIMIT_PER_MINUTE` raised to 600
- `GET /v2/chart/{symbol}` and the GraphQL `chart` field both route through a consolidated chart service that handles the cached named-`range` path and the uncached absolute-date (`start`/`end`) path with a parallel events fetch

### Fixed

- OpenAPI spec corrected: `GET /v2/quote/{symbol}` now documents a `404` (not `400`) for a not-found symbol, and the batch capital-gains response schema's `capital_gains` key corrected to `capitalGains` to match the server's actual camelCase JSON output

## [2.4.0] - 2026-03-09

No server-specific changes in this release; version bumped in lockstep with the library (this release's substantial changes were confined to the backtesting engine in the core library — see root `CHANGELOG.md`).

## [2.3.0] - 2026-02-25

### Added

- **`GET /v2/fear-and-greed`** — CNN Fear & Greed index via alternative.me, keyless
- **`GET /v2/fred/series/{id}`** and **`GET /v2/fred/treasury-yields?year=<u32>`** — FRED macro time series and the US Treasury yield curve; both disabled unless `FRED_API_KEY` is configured (`server/.env.template` documents the FRED API Terms of Use obligation for public deployments)
- **`GET /v2/crypto/coins?vs_currency=usd&count=50`** and **`GET /v2/crypto/coins/{id}`** — CoinGecko top-N and single-coin market data, keyless
- **`GET /v2/feeds?sources=<csv>&form_type=<str>`** — RSS/Atom news feed aggregation across 30+ named sources
- **`GET /v2/risk/{symbol}?interval=&range=&benchmark=`** — VaR, Sharpe/Sortino/Calmar, beta, and max-drawdown risk analytics
- **Dividend analytics** injected into `GET /v2/dividends/{symbol}`: the response now returns `{"dividends": [...], "analytics": {...}}`, reusing the chart data already cached by the ticker rather than an extra fetch
- OpenAPI spec massively expanded to document the new typed custom-screener field surface: categorical, price/market-cap, trading/volume, short-interest, valuation, and profitability/dividend field groups for equities, replacing the old short illustrative field list

### Changed

- `POST /v2/screeners/custom` now dispatches to the library's typed `EquityScreenerQuery` / `FundScreenerQuery` builders (routed by `quote_type`) instead of the old stringly-typed `ScreenerQuery`, returning distinct 400 responses for an invalid field name vs. an invalid operator
- Updated for the library's `ScreenerType` → `Screener` and `SectorType` → `Sector` renames
- Path parameter and error-message naming made consistent: `/v2/screeners/{screener_type}` → `/v2/screeners/{screener}`, `/v2/sectors/{sector_type}` → `/v2/sectors/{sector}`, `/v2/industries/{industry_key}` → `/v2/industries/{industry}` (URL structure unchanged — this only renames the documented path-parameter identifier and adjusts error-message wording)

## [2.2.1] - 2026-02-21

### Added

- **`?patterns=true` query parameter** on `GET /v2/chart/{symbol}` and `GET /v2/charts`: injects a per-candle `patterns` array into the JSON response, computed via the library's new candlestick pattern recognition; `null` entries mean no pattern was detected on that bar, and the array aligns 1:1 with `candles` (single) or each chart's `candles` (batch).
- OpenAPI spec updated with the new query parameter and a 20-variant nullable string enum schema for pattern names.

## [2.2.0] - 2026-02-14

### Added

- **SEC EDGAR endpoints**: `GET /v2/edgar/cik/{symbol}`, `GET /v2/edgar/submissions/{symbol}`, `GET /v2/edgar/facts/{symbol}`, and `GET /v2/edgar/search` (full-text search with `q`, `forms`, `start_date`, `end_date` filters). All require the `EDGAR_EMAIL` environment variable; without it, the endpoints return `503 Service Unavailable` instead of initializing.
  - `from`/`size` pagination parameters added to `GET /v2/edgar/search` (offset + page size, capped at 100).
- **Eight new batch endpoints** mirroring the existing single-symbol routes: `GET /v2/charts`, `/v2/dividends`, `/v2/splits`, `/v2/capital-gains`, `/v2/financials`, `/v2/recommendations`, `/v2/options`, `/v2/indicators` — each accepts a comma-separated `symbols` list and returns the same success/error batch shape.
- **Rate limiting middleware**: a process-wide (not per-IP) token bucket via `governor`, configurable through `RATE_LIMIT_PER_MINUTE` (default 60 req/min). Requests over the limit get `429 Too Many Requests` with a `Retry-After` header and a `retryAfterSeconds` field in the JSON body.
- **Prometheus metrics endpoint** (`GET /v2/metrics`, text exposition format): HTTP request counts/latencies and an in-flight gauge, cache hit/miss counters, WebSocket connection/message/subscribed-symbol gauges, an error counter by error type, and a rate-limit-rejection counter — all namespaced under `finance_query_` so they group cleanly in Grafana.
- Market-open detection (used to decide cache TTL / bypass behavior) now checks against US Eastern time via `chrono-tz` instead of the server process's local timezone.

### Fixed

- Error and WebSocket metrics are now actually recorded — the error counter (by `FinanceError` variant), WebSocket message sent/received counters, and the subscribed-symbols gauge were registered but never incremented before this fix. Metrics registration is now idempotent (guarded by `Once`) instead of panicking on a second `init()` call, and the unused Yahoo-call counter/histogram were dropped since nothing populated them.
- Docker builder image pinned to `bookworm` for GLIBC compatibility.

### Changed

- Internal: EDGAR access moved off a per-`AppState` `Arc<EdgarClient>` onto the library's process-wide EDGAR singleton (`edgar::init_with_config`), removing the client field from `AppState` entirely — no behavior change for callers.
- Internal: `Ticker`/`Tickers` construction switched from `::new()` to the builder pattern (`Ticker::builder(symbol).logo().build()`) to track the library's removal of `include_logo` from `quote()`/`quotes()`; the `GET /v2/quote` and `GET /v2/quotes` `logo` query parameter behaves exactly as before.

## [2.1.0] - 2026-01-13

### Added

- **`GET /v2/spark?symbols=<csv>&interval=<str>&range=<str>`**: batch sparkline endpoint returning only close-price series for multiple symbols in a single request, optimized for watchlist-style rendering; results are cached and share the same success/error batch shape as the other batch endpoints.

### Fixed

- Server build now enables the `indicators` feature on its `finance-query` dependency (required after indicators moved into their own feature-gated module in the library), and the Docker dependency-caching layer now also stages a dummy `finance-query-cli` build — both needed to fix a broken release image build.

## [2.0.1] - 2025-12-31

### Changed

- OpenAPI and AsyncAPI specs updated to reference the newly hosted production API (`https://finance-query.com` for REST, `wss://finance-query.com/v2/stream` for the WebSocket feed) alongside the existing local development server entries.

## [2.0.0] - 2025-12-31

Initial release of the server. Everything below was built up incrementally over ~six weeks (Nov 2025 – Dec 2025) into the `finance-query-server` Axum binary; this entry summarizes the full surface as it stood at the v2.0.0 tag rather than listing each incremental commit.

### Added

- **REST API under `/v2/*`**, backed by the library's `AsyncTicker`/`Ticker` and `finance::` module:
  - Quotes: `GET /v2/quote/{symbol}` and `GET /v2/quotes?symbols=<csv>`, both with an optional `?logo=true` company-logo enrichment
  - Charts and indicators: `GET /v2/chart/{symbol}?interval=&range=`, `GET /v2/indicators/{symbol}?interval=&range=`
  - Corporate actions: `GET /v2/dividends/{symbol}`, `GET /v2/splits/{symbol}`, `GET /v2/capital-gains/{symbol}` (all `?range=`)
  - Fundamentals: `GET /v2/financials/{symbol}/{statement}?frequency=annual|quarterly` (income/balance/cashflow), `GET /v2/holders/{symbol}/{holder_type}` (major/institutional/mutualfund/insider-transactions/insider-purchases/insider-roster), `GET /v2/analysis/{symbol}/{analysis_type}` (recommendations/price-targets/upgrades-downgrades/earnings-estimate/earnings-history/revenue-estimate)
  - News, options, transcripts: `GET /v2/news`, `GET /v2/news/{symbol}`, `GET /v2/options/{symbol}?date=`, `GET /v2/recommendations/{symbol}?limit=`, `GET /v2/transcripts/{symbol}` and `GET /v2/transcripts/{symbol}/all`
  - Discovery: `GET /v2/search`, `GET /v2/lookup?q=&type=&count=&logo=&region=` (type-filtered symbol lookup, distinct from free-text search), `GET /v2/quote-type/{symbol}`
  - Market-wide data: `GET /v2/market-summary`, `GET /v2/trending?region=`, `GET /v2/indices`, `GET /v2/sectors/{sector_type}`, `GET /v2/industries/{industry_key}`, `GET /v2/currencies`, `GET /v2/exchanges`, `GET /v2/hours`
  - Screeners: `GET /v2/screeners/{screener_type}?count=` for predefined screeners (gainers/losers/actives, etc.), plus `POST /v2/screeners/custom` accepting a typed JSON body (`filters: [{field, operator, value}]` with `eq`/`gt`/`gte`/`lt`/`lte`/`btwn` operators, `sortField`, `sortType`, `size`/`offset`) for arbitrary screener queries
  - Health: `GET /v2/health`, `GET /v2/ping`
- **Real-time price streaming** — `GET /v2/stream` WebSocket endpoint with a JSON `{"subscribe": [...]}` / `{"unsubscribe": [...]}` protocol. A process-wide `StreamHub` maintains a single upstream Yahoo Finance stream shared across all connected clients and ref-counts per-symbol subscriptions, so a symbol is only subscribed once upstream no matter how many WebSocket clients are watching it.
- **`format` and `fields` query parameters**, supported on nearly every endpoint: `format` selects `raw` / `pretty` / `both` numeric formatting via the library's `ValueFormat`; `fields` is a comma-separated top-level JSON field allow-list applied after formatting, letting callers trim response payloads to just what they need.
- **Optional Redis-backed response caching** (`redis-cache` Cargo feature, enabled by default) — `server/src/cache.rs` wraps a `redis::aio::ConnectionManager` behind a `Cache` type, keyed with a `v2:` prefix to avoid clashing with the legacy Python v1 deployment sharing the same Redis instance. TTLs are per endpoint category and market-hours-aware (shorter while open, longer while closed) — e.g. quotes 10s/60s, indices 15s/180s, historical/chart/options/indicators 60s/600s, sectors 5m/1h, holders/analysis 1h flat, financials 24h flat, transcripts 7 days flat. Caching degrades to a transparent no-op when `REDIS_URL` is unset or the connection fails.
- **OpenAPI 3.0 spec** (`server/openapi.yaml`) and **AsyncAPI spec** (`server/asyncapi.yaml`) documenting the full REST and WebSocket surface.
- **Uniform error responses** — library error variants are mapped to HTTP status codes (`SymbolNotFound` → 404, `AuthenticationFailed` → 401, `RateLimited` → 429, `Timeout` → 408, `ServerError` → the upstream status code, everything else → 500) and returned as a consistent `{"error": ..., "status": ...}` JSON body.
- **Docker deployment** — multi-stage `Dockerfile` (dependency-cached build stage, slim `debian:bookworm-slim` runtime image, non-root `appuser`), a `HEALTHCHECK` against `/v2/health`, and `.env.template` documenting all runtime configuration (`PORT`, `LOG_LEVEL`/`LOG_FORMAT`, `DEFAULT_INTERVAL`/`DEFAULT_RANGE`, per-endpoint default limits, optional `REDIS_URL`).
