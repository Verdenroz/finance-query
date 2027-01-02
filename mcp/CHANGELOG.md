# MCP Server Changelog

All notable changes to `fq-mcp`, the Model Context Protocol server exposing
`finance-query` to AI agents, will be documented in this file. Like the
server, it isn't published independently (it's a deployed binary, not a
crate) — its version number is bumped in lockstep with the root
[`CHANGELOG.md`](../CHANGELOG.md) via `make bump`, so version numbers and
dates here match that file. Versions with no MCP-relevant changes are
skipped entirely rather than listed as empty entries.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

## [4.0.0-rc.4] - 2027-01-02

Tools refuse blank, empty and zero inputs with invalid params, the batch
tools keep their data for an empty or unknown `fields`, and several
descriptions now say what the tool does. No tool is added, renamed or
removed.

### Changed

- **Blank, empty and zero inputs return invalid params**: a blank symbol
  or symbol list, a zero limit on batch dividends and the other count
  arguments, a blank or comma-holding coin id, and a symbol over 128
  characters (#1410, #1385).
- **`run_backtest` rejects a malformed `equity_cursor` or
  `trades_cursor`**, where it returned page 1 (#1406).
- **`region` parses in any case** (`us`, `Us`) (#1410).
- **`get_calendar` returns `economicError`** when the economic release
  dates fail with a retriable error (#1408).
- Batch error messages are rendered like single-symbol ones, with no
  setup advice or request URLs (#1383).

### Fixed

- Multi-symbol `get_chart`, `get_dividends` and `get_indicators` treat an
  empty `fields` like an omitted one, and `fields` of only unknown names
  fall back to the default data instead of failing (#1406).
- `get_fred_series` with `asOf` reports the series id (#1402).
- The `get_edgar_facts`, protocol TVL, commodity and futures,
  press release, index constituent, `get_recommendations`,
  `get_fails_to_deliver`, `get_symbol_details`, `get_sector_performance`
  and `get_indicators` descriptions match the providers and arguments the
  tools use (#1406, #1412).

## [4.0.0-rc.3] - 2026-12-28

Two tools return objects that list the symbols that failed, and the batch
tools keep their data for any field selection. No tool is added, renamed
or removed.

### Changed

- **`get_calendar` and `get_indices` return `{events, errors}` and
  `{quotes, errors}`** where they returned a bare list (#1293).
- **`get_earnings_surprises` returns `periodEnd` and `reportDate`** in
  place of `date` (#1227).
- **`get_treasury_auctions` reads TreasuryDirect** and drops `recordDate`
  (#1305).
- **`run_backtest` rejects `"1M"`**, naming `"1m"` and `"1mo"`, where it
  ran one-minute bars (#1301), and **rejects an `equity_limit` or
  `trades_limit` of 0**, whose cursor pointed back at the same page
  (#1318).
- **`get_calendar` returns events through the end of the last day** and
  opens on today's New York date, so today's dividends and expirations
  stay in all day (#1307).
- **`get_chart` and `get_dividends` with several symbols return at most
  25 rows per symbol** unless `limit` says otherwise, with `pageInfo`.
  Multi-symbol `get_dividends` entries are `{items, pageInfo}`, and
  multi-symbol `get_chart` with `start` or `end` returns invalid params
  (#1345).
- EDGAR facts data points carry `start`, `null` for instant facts (#1294),
  a transcript paragraph's `start` and `end` can be `null` (#1289), and
  crypto quotes report the base ticker as `symbol` (#1287).
- The `get_crypto_news` and `get_forex_news` descriptions say they fall
  back to GDELT without an FMP key (#1317).
- An unknown symbol returns invalid params, and a tool that needs an
  unconfigured EDGAR or FRED returns an internal error (-32603) where it
  returned invalid params (#1338, #1346).

### Fixed

- `get_chart`, `get_indicators` and `get_dividends` with several symbols
  keep each symbol's data when `fields` names a field inside it, such as
  `candles` or `amount` (#1311).
- `search` returns news and pages through every quote, where news was
  always empty and quotes stopped at 10 (#1265).
- A `search` or `lookup` query with a line break works (#1361).
- Missing provider data, an unknown CoinGecko coin and an unknown World
  Bank indicator return invalid params where they returned an internal
  error (#1350, #1331, #1352).

## [4.0.0-rc.2] - 2026-12-21

Tool results follow the library's rc.2 names, and two tools that failed on
some inputs work. No tool is added, renamed or removed.

### Changed

- **`get_company_profile` and `get_edgar_search` return CIKs as numbers**
  without zero padding, and `get_company_profile` names the market cap
  `marketCap` where it was `marketCapitalization` (#1177, #1178).
- **`get_ratios_ttm` keys are renamed:** `priceToEarningsRatio`,
  `priceToFreeCashFlowRatio`, `debtToAssetsRatio`, `debtToEquityRatio` and
  `interestCoverageRatio`, and the default selection uses them (#1180).
- **A similar symbol's `score` can be null** in `get_recommendations`
  results from providers that don't score peers (#1172).
- **`get_press_releases` rejects a `limit` above 50** (#1193).

### Fixed

- `get_chart` and `get_dividends` with more than one symbol failed schema
  validation on every call. Both return the per-symbol list again (#1166).
- `get_chart` with `start` keeps the requested `interval`, where it
  returned daily candles (#1136).

## [4.0.0-rc.1] - 2026-12-18

Tool parameters and results follow the library's 4.0 names and units. Two
tools are new and no tool is renamed or removed.

### Added

- `custom_screener` runs a stock or mutual fund screener from a boolean
  filter tree, with sorting and extra columns, and `screener_fields` lists
  the fields, units, operators and allowed values it accepts for a quote
  type (#1017).

### Changed

- **`run_backtest` parameters are renamed** with no aliases:
  `commission_pct`, `slippage_pct`, `maintenance_margin_pct`,
  `stop_loss_pct` and `take_profit_pct` become `*_rate`, and
  `position_size_pct` becomes `position_size_fraction`. Values are
  unchanged (#914).
- **`run_backtest` results are fractions with camelCase keys.**
  `total_return_pct`, `annualized_return_pct`, `avg_trade_return_pct`,
  `avg_win_pct`, `avg_loss_pct` and `return_pct` are `totalReturn`,
  `annualizedReturn`, `avgTradeReturn`, `avgWinReturn`, `avgLossReturn` and
  `netReturn`, with values 100 times smaller. `max_drawdown_pct`,
  `drawdown_pct` and `time_in_market_pct` are `maxDrawdown`, `drawdown` and
  `timeInMarket` with the same values. Every other key in the metrics,
  trades and equity points is camelCase too (#741, #991).
- **`get_quote`, `get_company_profile`, `search`, `lookup` and `screener`
  results drop Yahoo's casing**, with the same renames as the REST API:
  `averageDailyVolume10d`, `gmtOffsetMs`, `firstTradeDate`, `sectorDisplay`,
  `exchangeDisplay`, `addressLine1` and the rest (#957).
- **`get_financials` metric keys are snake_case**, the same for every
  provider (`total_revenue`, not `TotalRevenue`), and its `metrics` filter
  takes those names (#784).
- **Percent fields from `get_quote`, `get_holders` and `get_analysis` are
  percent points.** Earnings surprise, institution and fund holdings,
  key-statistics percents and performance returns are no longer fractions
  (#904, #747).
- **Volume in candles and quotes is a float** (`1234.0`) (#808, #904).
- **`fiveYearAvgDividendYield` from `get_quote` is a fraction** like
  `dividendYield`: `0.46` becomes `0.0046` (#949).
- **The 52-week change fields are renamed.** In `get_quote`,
  `week52Change` and `sandP52WeekChange` are `fiftyTwoWeekChangePercent`
  and `sp500FiftyTwoWeekChangePercent`, in percent points. `screener` rows
  keep `fiftyTwoWeekChange` (#904).
- **`quoteType` is spelled one way.** `lookup` returns `EQUITY` where it
  returned `equity`. A `quoteType` or `marketState` the server does not
  know is `UNKNOWN` (#960).
- **`get_crypto` keys follow the library.** `currentPrice`,
  `priceChangePercentage24H` and `totalVolume` are `price`,
  `changePercent24h` and `volume24h`, and the global
  `marketCapChangePercentage24HUsd` is `marketCapChangePercent24hUsd`
  (#988).
- **`get_treasury_auctions` keys are spelled out.** `intRate` and
  `offeringAmt` are `interestRate` and `offeringAmount` (#988).
- **Polygon.io is named Massive.** A `provider` value in a result is
  `massive`, and the server reads `MASSIVE_API_KEY`, then
  `POLYGON_API_KEY` (#989).
- **Error messages name providers by id** (`fred`, not `FRED`) (#926).
- `run_backtest` names the strategy `strategyName` where the key was
  `strategy`, and reports trade `side` and signal `direction` in lowercase
  (`long`, `scale_in`) (#1030).
- `run_backtest` metrics read `maxDrawdownBars`, `avgTradeDurationSecs`,
  `avgWinDurationSecs`, `avgLossDurationSecs` and `maxIdleSecs`.
  `profitFactor`, `calmarRatio`, `omegaRatio`, `tailRatio`, `sharpeRatio`,
  `sortinoRatio`, `kellyCriterion`, `recoveryFactor` and `martinRatio`
  are `null` when the ratio is unbounded, as are `omegaRatio` and
  `kellyCriterion` from `get_risk` (#1042, #1048). `get_risk` reads
  `sharpeRatio`, `sortinoRatio`, `calmarRatio`, `kellyCriterion` and
  `omegaRatio` where it read `sharpe`, `sortino`, `calmar`, `kelly` and
  `omega`, and its VaR and CVaR fields can be `null` (#1083).
- The HTTP transport is rate-limited per client address and answers 429
  over the limit. A symbol list over 100 is rejected, and `run_backtest`
  rejects an interval or range it cannot parse where it used a default
  (#1086).
- `run_backtest` reports `sqn` as `null` for fewer than 2 trades or
  identical trade returns, and `tailRatio` as `null` for fewer than 2
  trades (#1060).
- `get_indicators` reads `elderRay` where it read `bullBearPower` or
  `elderRayIndex` (#1042, #1077).
- The `screener` tool names its parameter `screener` where it was
  `screener_type`, and the result's `type` reads `most-actives` where it
  read `MOST_ACTIVES` (#1029).
- `get_holders` rows use `heldPercent` and `changePercent` for `pctHeld`
  and `pctChange`, `get_options` contracts `changePercent` for
  `percentChange`, and `get_protocol_tvl` `changePercent1d` and
  `changePercent7d` for `change1DPercent` and `change7DPercent`. A market
  time's `status` reads `REGULAR` or `CLOSED` where it read `open` or
  `closed` (#1031).
- `get_market_calendar` economic detail reads `changePercent` where it
  read `changePercentage`. `get_feeds` entries read `link` and
  `publishedAt`, a number of epoch seconds, where they read `url` and
  `published`, and the default fields follow (#1041).
- A market holiday entry's `status` reads `CLOSED` or `EARLY_CLOSE`, and a
  market status entry reports the session in `marketState` where it used
  `status` (#1047).
- `get_news`, `get_crypto_news` and `get_forex_news` items read `image`
  where they read `img`. It is not among the default fields (#1058).
- `custom_screener` results report `total` as `null` when Yahoo sends no
  total, where it read `0`, and a screener quote's `shortName` and
  `exchange` can be `null` (#1059).
- `get_transcripts` returns flat transcripts: `symbol`, `quarter`, `year`,
  `date`, `title`, `url`, and `paragraphs` paged with `paragraph_limit` and
  `paragraph_cursor`. A paragraph carries the speaker's `speaker`, `role`
  and `company` where it carried an integer index into `speakerMapping`.
  The `transcript` tree, `eventId` and the metadata block are gone, and
  `fields` takes `symbol`, `quarter`, `year`, `date`, `title`, `url`,
  `text` and `paragraphs`. `get_earnings_transcript` gains `title` and
  `url` (#1062).
- `get_fred_series` with an `as_of` that is not a `YYYY-MM-DD` date, and
  `get_edgar_search` with such a `start_date` or `end_date`, return an
  invalid-params error where the value used to go to the provider (#1061).
- `get_edgar_submissions` returns `null` for a filing's `filingDate` or
  `reportDate` where it returned `""` (#1063).
- `get_market_calendar` with a `from` or `to` that is not a date returns
  an invalid-params error (#1064).
- `get_options` takes `expiration` as a `YYYY-MM-DD` string where it took
  epoch seconds, and returns expirations in the same form: `"2026-07-20"`
  where it returned `1784505600`. `contractSize` is removed from
  contracts (#1084).
- `get_edgar_submissions` filings can have a `null` `size`,
  `primaryDocument` or `primaryDocDescription`. A CIK is a number where it
  was a string, and `get_filing_sections` keys the 10-K sections
  `risk_factors` and `mdna` where they were `item_1a` and `item_7`
  (#1080, #1094).
- `get_press_releases` items read `publishedAt`, epoch seconds, where they
  read `date`. `get_market_hours` reports `open`, `close` and `time` as
  epoch seconds where they were ISO 8601 strings, and `get_sector` and
  `get_industry` research `reportDate` is epoch seconds (#1080).
- `get_news`, `get_crypto_news` and `get_forex_news` items can have a
  `null` `source` or `image`, and `time` is gone; read `publishedAt`
  (#1080).
- `get_market_summary` reports `regularMarketTime` as epoch seconds and
  has no `spark`. `search` quotes drop `isYahooFinance`, `dispSecIndFlag`
  and `score`, and `get_symbol_details` reads `delistedAt`, epoch seconds,
  where it read `delistedUtc` (#1102).
- `run_backtest` reports `annualizedReturn`, `winRate`, the trade return
  and duration averages, `largestWin`, `largestLoss` and `expectancy` as
  `null` when the run has no value for them, and its ratios as `null`
  where they were `0.0` (#1101).
- `get_treasury_auctions` reads `highDiscountRate`, `competitiveAccepted`,
  `noncompetitiveAccepted` and `federalReserveAccepted`, and
  `get_index_constituent_changes` reads `addedSymbol` and `removedSymbol`
  (#1095).
- `get_crypto` returns uppercase `symbol` values, and a `count` of 0
  is an invalid-params error (#1093).
- An indicator error from `get_indicators` is an invalid-params error
  where it was an internal error, and a provider with no API key
  configured is an internal error where it was an invalid-params error
  (#1110).
- `get_market_calendar` economic events read `releaseId`, a number, where
  they read `seriesId`, earnings `isEstimate` can be `null`, and IPO
  `actions` read lowercase (#1106).
- `run_backtest` reads `martinRatio` where it read `serenityRatio`, and
  `run_backtest` and `get_risk` read `ulcerIndexPercent` where they read
  `ulcerIndex`. `run_backtest` gains `annualizedVolatility` and
  `payoffRatio`, annualizes on the charted symbol's calendar and reports
  total-return benchmark figures (#1109).

### Fixed

- `get_crypto` escapes `vs_currency` before it builds the query (#1074).
- The hosted image is built with the backtesting feature, so `run_backtest`
  is served (#777).
- A bad argument answers with an invalid-params error, and a server-side
  failure with an internal error (#1033).

## [3.4.0] - 2026-11-18

Every tool advertises a title and read-only hints, `fq-mcp` is listed on the
MCP Registry, and `rmcp` moves to 3.9.

### Added

- **Tool titles and hints.** Each of the 65 tools carries a human-readable
  title plus read-only, non-destructive, idempotent and open-world hints, so
  a client can tell that none of them changes anything (#627).
- **MCP Registry listing.** A `server.json` with the hosted endpoint is
  published to the registry on each tagged release (#626).

### Changed

- **`rmcp` 1.8 → 3.9.** The Streamable HTTP transport rejects POST bodies
  above 4 MiB with `413 Payload Too Large`, and the server also accepts
  stateless `2026-07-28` requests. Tool names, parameters and schemas are
  unchanged (#608).
- **Change percent is in percent.** `get_quote`, `get_futures`,
  `get_commodity`, `get_sector`, `get_industry` and
  `get_sector_performance` report `0.39` where they reported `0.0039`
  (#634).
- **RSI values change.** `get_indicators` uses Wilder's smoothing for RSI
  and stochastic RSI and now matches TA-Lib and TradingView (#644).
- The Compose service loads `server/.env`, the file the REST server reads.
  A self-hosted setup that kept `FRED_API_KEY` or `EDGAR_EMAIL` only in the
  root `.env` must move them (#637).

### Fixed

- Batch quotes fill every field Yahoo's batch endpoint sends and keep the
  requested order (#635).
- The hosted server has its FRED key again. It answered `FRED is not
  configured` while the REST server on the same host served FRED (#637).

### Security

- Bumped `rmcp` 1.8.0 → 3.9.0 (RUSTSEC-2026-0462). `fq-mcp` does not enable
  the affected client features (#608).
- Bumped `quinn-udp` 0.5.15 → 0.5.16 (RUSTSEC-2026-0538) (#642).
- The Docker image rebuilds its runtime stage on every build, which clears
  CVE-2026-109518 and CVE-2026-107161 in Debian packages (#605).

## [3.3.1] - 2026-11-07

Building the provider routing at startup no longer contacts Yahoo.

### Changed

- **The Yahoo handshake moved to the first tool call that needs it.**
  Building the provider routing at startup no longer performs it.

### Security

- Bumped `rustls-webpki` 0.103.15 → 0.103.16 (RUSTSEC-2026-0382), which every
  outbound HTTPS connection uses (#562).

## [3.3.0] - 2026-10-19

`get_protocol_tvl` answers for every DefiLlama protocol, and
`get_market_calendar` returns Nasdaq's full earnings row.

### Changed

- **`get_market_calendar`** earnings entries include `company`,
  `estimateCount`, `surprisePercent`, `previousEps`, `previousReportDate` and
  `marketCap`.
- The `debian` base image in `finance-query-mcp/Dockerfile` was bumped to a
  current digest. Routine refresh; no CVE fix is claimed.

### Fixed

- **`get_protocol_tvl` and `get_protocol_tvl_history`** no longer fail for
  protocols CoinGecko doesn't list, and `get_protocol_tvl` no longer times out
  on large protocols.

### Security

- Bumped `rustls` 0.23.45 → 0.23.46 (RUSTSEC-2026-0346, RUSTSEC-2026-0347,
  RUSTSEC-2026-0348, RUSTSEC-2026-0349), which every outbound HTTPS and
  WebSocket connection uses.

## [3.2.0] - 2026-10-02

`get_company_profile` returns the new identifier fields, and a misconfigured
provider no longer stops the hosted server from starting.

### Changed

- **`get_company_profile`** now returns `isin`, `cusip`, `cik`, `ipoDate`,
  `active` and the `isEtf`/`isAdr`/`isFund` flags by default, and is answered
  by FMP as well as Alpha Vantage, depending on which key is configured.
- **`get_symbol_details`** accepts the new `active`, `delistedUtc`,
  `compositeFigi`, `shareClassFigi` and `providerId` fields.
- The `rust` and `debian` base images in `finance-query-mcp/Dockerfile` were
  bumped to current digests. Routine refreshes; no CVE fix is claimed.

### Fixed

- **A blank provider key no longer panics at startup.** A set-but-empty key
  variable counted as configured, so the provider was routed with no client.

### Security

- Bumped `rustls` 0.23.43 → 0.23.45 (RUSTSEC-2026-0285: TLS 1.3 handshake
  messages incorrectly accepted across encryption level boundaries, medium
  severity), which every outbound HTTPS and WebSocket connection uses.

## [3.1.0] - 2026-09-12

One new tool, and a fix for a route-table failure that made the hosted server
deny capabilities it actually had.

### Added

- **`get_treasury_auctions`** — Treasury auction results with the
  primary-dealer/direct/indirect bidder split, and the announced schedule of
  auctions not yet held. Keyless via FiscalData, with the standard `fields`
  selection and pagination contracts.

### Changed

- The `rust` and `debian` base images in `finance-query-mcp/Dockerfile` were
  bumped to current digests. Routine refreshes; no CVE fix is claimed.

### Fixed

- **`finance-query.com/mcp` denied capabilities it had.** A failed Yahoo
  handshake during provider construction discarded the entire route table
  rather than the one provider, so the hosted server reported that Yahoo does
  not support Treasury auctions while the same data over GraphQL worked.

### Security

- No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment
  were fixed in the MCP server or its direct dependencies in this release.

## [3.0.0] - 2026-08-30

The tool surface doubles from 32 to 64: the backtesting engine is exposed over MCP for the first time, and every operation from the library's keyless-provider wave gets a tool.

### Added

- **`run_backtest`** — exposes the backtesting engine over MCP for the first time (prebuilt strategy, symbol, interval/range, commission, short selling), extended with the new leverage, margin, and borrow-cost knobs and peak-leverage reporting as the engine gained them. The equity curve and trade log paginate through the shared `Connection` plumbing (`equity_limit`/`equity_cursor`, `trades_limit`/`trades_cursor`).
- **`get_forex`** — forex pair quotes (only `get_forex_news` existed before), keyless via Frankfurter/ECB.
- **30 further tools** covering the newly routed operations: `get_congressional_trades`, `get_fails_to_deliver`, `get_short_volume`, `get_protocol_tvl`(+`_history`), `get_symbol_details`, `get_company_profile`, `get_etf_profile`, `get_index_constituents`, `get_index_constituent_changes`, `get_sector_pe`, `get_sector_performance`(+`_history`), `get_earnings_surprises`, `get_earnings_transcript`, `get_executive_compensation`, `get_grading_actions`, `get_price_target_consensus`, `get_price_target_summary`, `get_rating_consensus`, `get_key_metrics_ttm`, `get_ratios_ttm`, `get_press_releases`, `get_filing_sections`, `get_risk_factors`, `get_market_calendar`, `get_commodity`, `get_futures`, `get_forex_news`, and `get_crypto_news` — each with the standard `fields` selection and pagination contracts.

### Fixed

- **Seven tools were undiscoverable** — they had no route marker, so `mcp-tools.json` never listed them; one marker named `get_forex` while nothing implemented it, so the manifest advertised a tool that did not exist. Markers and tools are reconciled, and the manifest freshness check now runs with the `backtesting` feature so `run_backtest` cannot silently drop out of it.
- **Financing prorated by bar interval** on `run_backtest` — an intraday run charged borrow and margin rates as if every bar were a day, undercharging by the intraday bar multiple.
- The shared GraphQL bridge fixes land here too: string arguments are quoted in generated queries (unquoted values parsed as enums and were rejected), and two crypto field names use the correct camelCase (`change1DPercent`).

## [2.8.0] - 2026-07-10

Bridges every MCP tool through the same in-process GraphQL schema that powers the REST API, adding consistent field selection and pagination — and folding several paired batch tools into their singular counterparts along the way. **This includes a breaking change to the MCP tool surface**: six tools disappeared (see Changed below).

### Added

- **`get_calendar`** tool — aggregates upcoming earnings dates, ex-dividend/payment dates, and standard monthly options expirations across one or more symbols (`symbols`, `range`) into a single time-sorted list; with the `fred` feature, market-wide economic releases (CPI, NFP, GDP, …) are appended.
- **`fields` param** on most tools — comma-separated GraphQL field names, validated against the same typed `VALID_FIELDS` allow-lists REST uses (`server/src/graphql/fields.rs`); omitted falls back to a curated default response instead of the full object.
- **`limit`/`cursor` params** on every list-returning tool — MCP now always paginates (unlike REST, which stays unpaginated by default), so `get_feeds`, `get_news`, `get_dividends`, `get_chart`, `get_holders`, `search`, `get_quote`/`get_indicators` (multi-symbol), `get_options`, `get_fred_series`, `get_edgar_facts`, `get_edgar_submissions`, `get_treasury_yields`, and `get_crypto` all now return `{"items": [...], "pageInfo": {"hasNextPage": bool, "endCursor": "..."}}` even when the caller passes neither param.
- **`lang` param on quote/news/search tools** now also flows through the shared GraphQL layer for translated text fields (dictionary tier always on; ML-backed only when the deployed binary has `translation-offline` enabled).
- **Prometheus metrics** (`src/metrics.rs`) — per-tool call counts (`finance_query_mcp_tool_calls_total{tool,status}`), latency histogram (`finance_query_mcp_tool_call_duration_seconds{tool}`), and an in-flight gauge, recorded in a manual `ServerHandler::call_tool` chokepoint covering all 32 tools; exported at `GET /metrics` on the HTTP transport (internal-only — Caddy never forwards it). Part of the production-monitoring overhaul (#222).

### Changed

- **Breaking: paired batch tools were merged into their singular counterparts.** Each now accepts one *or more* comma-separated symbols in the existing single-symbol param, returning the flat single-item shape for one symbol and a `{items, errors}` batch shape for multiple:
  - `get_quotes` → folded into `get_quote` (`symbols` param)
  - `get_charts` → folded into `get_chart` (`symbols` param; `start`/`end` absolute timestamps remain single-symbol-only)
  - `get_batch_financials` → folded into `get_financials`
  - `get_batch_indicators` → folded into `get_indicators`
  - `get_batch_dividends` → folded into `get_dividends`
  - `get_crypto_coins` → renamed to `get_crypto` (no batch merge; same shape)
- Every tool's response now flows through the shared GraphQL schema (`finance-query-mcp/src/tools/gql.rs`) instead of hand-rolled fetch/serialize logic per tool, so MCP and REST responses stay structurally consistent going forward.
- `get_news` responses continue to auto-populate a `sentiment` field per article (VADER, from the `sentiment` feature) and `get_holders`/`get_analysis` now route through the resolvers that also received a debug-build stack-overflow fix on the server side (split multi-branch async closures into monomorphic per-type service functions), benefiting both transports.
- **Production image temporarily builds with `translation` instead of `translation-offline`** (`deploy.yml`) — the current VPS only has 2 CPUs and can't spare the headroom CTranslate2 inference needs, so the deployed `fq-mcp` falls back to dictionary-tier-only translation until the VPS is upsized. No code change — `translation-offline` remains fully supported for self-hosted deployments with adequate CPU.

### Fixed

- **`MCP_ALLOWED_HOSTS`** env var / `--allowed-hosts` CLI flag added to `fq-mcp`, merged with the always-allowed loopback hosts and passed to `StreamableHttpServerConfig::with_allowed_hosts`. The hosted server (`finance-query.com/mcp`) was returning 403 on every request because `rmcp`'s streamable HTTP transport defaults to loopback-only DNS-rebinding protection, and the public `Host` header forwarded through the Caddy reverse proxy was being rejected; default (unset) behavior is unchanged.

### Security

- Bumped `anyhow` 1.0.102 → 1.0.103 (RUSTSEC-2026-0190, unsoundness in
  `Error::downcast_mut()`), and, when built with `translation-offline`,
  `cxx` 1.0.194 → 1.0.197 (RUSTSEC-2026-0202, unsound) — both via a
  workspace-wide lockfile bump (see root `CHANGELOG.md`); no MCP code
  change.

## [2.7.0] - 2026-06-18

### Added

- **Translation (`lang` param)** — text-bearing tools (quotes, batch quotes, news, search, and more) gain an optional `lang` param (BCP 47, e.g. `"ja"`, `"zh-Hant"`) that translates human-readable response fields; English or omitted means no translation. A built-in dictionary tier (sector names, security types, officer titles) always applies; free-form text (summaries, news titles, transcripts) additionally translates when the deployed binary is built with the optional `translation-offline` feature. The offline model is now preloaded in the background at startup (`tokio::spawn` in `main.rs`) so the first translated tool call after boot doesn't pay the cold-load cost.
- **Sentiment scoring on `get_news`** — the `sentiment` feature (offline VADER lexicon scoring, no API key/network) is now enabled in `finance-query-mcp/Cargo.toml`, so `get_news` results automatically gain a `Bullish`/`Neutral`/`Bearish` `sentiment` field per article with zero additional tool wiring.

### Changed

- The production Docker image now builds `fq-mcp` with `translation-offline` enabled (previously shipped dictionary-tier-only), swapping the offline backend from the 600 MB multilingual NLLB-200 model to per-language opus-mt bilingual models (~80–210 MB each, ~48 languages, downloaded lazily on first use and cached under `$HF_HOME/argos`) — roughly halving cold translation latency and narrowing the cross-language spread.

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment were fixed in `finance-query-mcp` or its direct dependencies in this release. The offline translation backend downloads opus-mt models over HTTPS on first use and caches them locally; no network call is made unless `translation-offline` is enabled and a non-English language is requested.

## [2.6.1] - 2026-05-27

### Changed

- **`get_quote`/`get_quotes` responses now default to `Raw` format** (raw numeric values only) instead of `Both` (raw + pretty-formatted strings), matching the library-wide `Quote<F: Format>` default change.

### Security

No publicly known run-time vulnerabilities with a CVE or RUSTSEC assignment were fixed in `finance-query-mcp` or its direct dependencies in this release.

## [2.6.0] - 2026-05-21

### Changed

- **Docker image hardening**: the `fq-mcp` build now pins its base images (`rust:1-slim-bookworm`, `debian:bookworm-slim`) to a digest instead of a floating tag, and builds the release binary with `cargo auditable` so a pulled image can be scanned for known vulnerabilities via `cargo audit bin`.

### Fixed

- `get_dividends` now computes analytics directly from the already-fetched dividend list via `DividendAnalytics::from_dividends` instead of a separate `Ticker::dividend_analytics` call, avoiding redundant work with no change to the tool's response shape.

## [2.4.3] - 2026-03-27

### Fixed

- Docker image build was broken by the new backtesting/indicators `[[bench]]` targets registered in the workspace manifest for this release's perf work — Cargo validates bench source paths during workspace resolution even when a build only targets `fq-mcp`. The dummy-dependency-cache layer now stubs each bench target (`indicators`, `backtesting`, `ticker`, `tickers`, `finance`, `stream`) and the final build stage copies the real `benches/` directory before compiling.

## [2.4.1] - 2026-03-18

Initial release of `fq-mcp`, the Model Context Protocol server exposing `finance-query` to AI agents (Claude Code, Claude Desktop, Cursor, Windsurf, Zed, Continue, VS Code Copilot, and other MCP-compatible clients), hosted at `https://finance-query.com/mcp`.

### Added

- **Transport**: `stdio` by default (for local/editor integrations) or streamable HTTP (stateless, JSON responses) via `--transport http` / `MCP_TRANSPORT=http`, binding `MCP_ADDR` (default `0.0.0.0:3000`); ships with a `Dockerfile` and a `/health` endpoint for the HTTP deployment.
- **36 tools** covering the full library surface:
  - Quotes and corporate data: `get_quote`/`get_quotes`, `get_recommendations`, `get_splits`, `get_dividends`/`get_batch_dividends`, `get_holders`, `get_analysis`
  - Charts and technicals: `get_chart`/`get_charts`, `get_spark`, `get_indicators`/`get_batch_indicators`
  - Financials: `get_financials`/`get_batch_financials`
  - Discovery: `search`, `lookup`, `screener`
  - News and market context: `get_news`, `get_feeds`, `get_market_summary`, `get_fear_and_greed`, `get_trending`, `get_indices`, `get_market_hours`, `get_sector`, `get_industry`
  - SEC EDGAR: `get_edgar_facts`, `get_edgar_submissions`, `get_edgar_search` (require `EDGAR_EMAIL`)
  - Other analytics: `get_risk`, `get_crypto_coins`, `get_options`, `get_fred_series` (requires `FRED_API_KEY`), `get_treasury_yields` (keyless), `get_transcripts`
- **`get_chart` absolute date range**: optional `start`/`end` Unix-timestamp params that override `range` when set, routed through the same chunked `chart_range` path as the library and REST API.
- Optional env-gated integrations: `EDGAR_EMAIL` (SEC EDGAR) and `FRED_API_KEY` (FRED series; `get_treasury_yields` needs no key) — tools degrade gracefully with a warning at startup when unset rather than failing to boot.
- Auto-generated MCP tools reference page (`docs/server/mcp-reference.md`) built from the live tool/parameter definitions.

### Fixed

- HTTP transport routing behind the production Caddy reverse proxy: the service was first moved from `/mcp` to serving at the router root (`uri strip_prefix /mcp` in Caddy) to match the proxy's path rewriting, then switched from `nest_service("/", ...)` to `fallback_service(...)` so `/health` no longer gets swallowed by the MCP handler.
