//! GraphQL → MCP bridge: field-selection building and error mapping.
//!
//! Mechanism A: `build_selection` validates caller-requested field names against a
//! typed allow-list, then joins them into a GraphQL selection-set string. Field
//! names are spliced directly into the query (they only pass through after exact
//! matching against `VALID_FIELDS`, never as raw caller input), while scalar
//! arguments always go through `async_graphql::Variables`.
//!
//! Mechanism B: `gql_errors_to_mcp` maps `async_graphql::Response::errors` to
//! `McpError`, using the `status` extension when present (same taxonomy as the
//! REST error mapper).

use async_graphql::Response;
pub use finance_query_server::graphql::fields::{
    CALENDAR_EVENT_UNION_SELECTION, DIVIDENDS_COMPOSITE_FIELDS, EDGAR_FACTS_COMPOSITE_FIELDS,
    EDGAR_SUBMISSIONS_COMPOSITE_FIELDS, GQL_CALENDAR_VALID_FIELDS, GQL_CANDLE_VALID_FIELDS,
    GQL_CHART_META_VALID_FIELDS, GQL_CHART_VALID_FIELDS, GQL_COIN_VALID_FIELDS,
    GQL_COMMODITY_QUOTE_VALID_FIELDS, GQL_COMPANY_PROFILE_VALID_FIELDS,
    GQL_CONGRESSIONAL_TRADE_VALID_FIELDS, GQL_DIVIDENDS_VALID_FIELDS,
    GQL_EARNINGS_ESTIMATE_COMPOSITE, GQL_EARNINGS_ESTIMATE_VALID_FIELDS,
    GQL_EARNINGS_HISTORY_COMPOSITE, GQL_EARNINGS_HISTORY_VALID_FIELDS,
    GQL_EARNINGS_SURPRISES_COMPOSITE, GQL_EARNINGS_SURPRISES_VALID_FIELDS,
    GQL_EARNINGS_TRANSCRIPT_VALID_FIELDS, GQL_EDGAR_FACTS_VALID_FIELDS,
    GQL_EDGAR_SUBMISSIONS_VALID_FIELDS, GQL_ETF_COUNTRY_WEIGHTING_COMPOSITE,
    GQL_ETF_HOLDING_COMPOSITE, GQL_ETF_PROFILE_VALID_FIELDS, GQL_ETF_SECTOR_WEIGHTING_COMPOSITE,
    GQL_FAIL_TO_DELIVER_VALID_FIELDS, GQL_FEAR_AND_GREED_VALID_FIELDS, GQL_FEEDS_VALID_FIELDS,
    GQL_FILING_SECTION_VALID_FIELDS, GQL_FOREX_QUOTE_VALID_FIELDS, GQL_FUTURES_QUOTE_VALID_FIELDS,
    GQL_GRADING_HISTORY_COMPOSITE, GQL_GRADING_HISTORY_VALID_FIELDS,
    GQL_INDEX_CONSTITUENT_VALID_FIELDS, GQL_INDICATORS_VALID_FIELDS, GQL_INDUSTRY_VALID_FIELDS,
    GQL_INSIDER_PURCHASES_VALID_FIELDS, GQL_INSIDER_ROSTER_COMPOSITE,
    GQL_INSIDER_ROSTER_VALID_FIELDS, GQL_INSIDER_TRANSACTIONS_COMPOSITE,
    GQL_INSIDER_TRANSACTIONS_VALID_FIELDS, GQL_INSTITUTIONAL_HOLDERS_VALID_FIELDS,
    GQL_LOOKUP_RESULTS_VALID_FIELDS, GQL_MACRO_SERIES_VALID_FIELDS, GQL_MAJOR_HOLDERS_VALID_FIELDS,
    GQL_MARKET_CALENDAR_VALID_FIELDS, GQL_MARKET_HOURS_VALID_FIELDS,
    GQL_MARKET_SECTOR_PE_VALID_FIELDS, GQL_MARKET_SECTOR_PERFORMANCE_VALID_FIELDS,
    GQL_MARKET_SUMMARY_VALID_FIELDS, GQL_MUTUAL_FUND_HOLDERS_VALID_FIELDS, GQL_NEWS_VALID_FIELDS,
    GQL_OPTIONS_VALID_FIELDS, GQL_OWNER_FIELDS, GQL_PRESS_RELEASE_VALID_FIELDS,
    GQL_PRICE_TARGET_CONSENSUS_VALID_FIELDS, GQL_QUOTE_VALID_FIELDS,
    GQL_RATING_CONSENSUS_VALID_FIELDS, GQL_RECOMMENDATION_TREND_COMPOSITE,
    GQL_RECOMMENDATION_TREND_VALID_FIELDS, GQL_RECOMMENDATION_VALID_FIELDS,
    GQL_RISK_FACTOR_VALID_FIELDS, GQL_SCREENER_RESULTS_VALID_FIELDS,
    GQL_SEARCH_RESULTS_VALID_FIELDS, GQL_SECTOR_VALID_FIELDS, GQL_SPARK_VALID_FIELDS,
    GQL_SPLIT_VALID_FIELDS, GQL_TREASURY_AUCTION_VALID_FIELDS, GQL_TREASURY_YIELD_VALID_FIELDS,
    GQL_TRENDING_VALID_FIELDS, GQL_UPCOMING_AUCTION_VALID_FIELDS, INDICATOR_COMPOSITE_FIELDS,
    INDUSTRY_COMPOSITE_FIELDS, LOOKUP_RESULTS_COMPOSITE_FIELDS, MACRO_SERIES_COMPOSITE_FIELDS,
    MARKET_CALENDAR_DETAIL_UNION_SELECTION, MARKET_HOURS_COMPOSITE_FIELDS, NEWS_COMPOSITE_FIELDS,
    OPTIONS_COMPOSITE_FIELDS, RECOMMENDATION_COMPOSITE_FIELDS, SCREENER_RESULTS_COMPOSITE_FIELDS,
    SEARCH_RESULTS_COMPOSITE_FIELDS, SECTOR_COMPOSITE_FIELDS, escape_gql_string,
    gql_string_list_literal, unwrap_field, unwrap_ticker_field,
};
pub use finance_query_server::graphql::pagination::{
    build_connection_selection, build_paginated_composite_selection, connection_nodes,
    connection_page_info,
};
use rmcp::ErrorData as McpError;

use crate::error::invalid_params;

// ── Pagination ────────────────────────────────────────────────────────────
//
// MCP pagination is on by default (unlike REST, which defaults off): every
// list-returning tool always applies a page-size cap, even when the caller
// omits `limit`, to keep responses within an LLM's context budget. Per-domain
// overrides exist only where an existing default must be preserved for
// continuity (e.g. news stays 10).

/// Default page size applied when a tool's `limit` param is omitted.
pub const DEFAULT_MCP_PAGE_SIZE: u32 = 25;

/// Always wrap a Connection JSON value as `{ items, pageInfo }` for MCP,
/// unlike REST's `unwrap_connection`, there's no "unpaginated" mode since
/// pagination is on by default for this transport.
pub fn wrap_connection(data: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "items": connection_nodes(&data),
        "pageInfo": connection_page_info(&data),
    })
}

/// Always wrap one nested field within an object as `{items, pageInfo}`, for
/// wrapper types where only one nested list is paginated (dividends, chart
/// candles, search quotes, holders ownership/transaction/roster lists).
pub fn wrap_nested_connection(mut data: serde_json::Value, field: &str) -> serde_json::Value {
    if let Some(obj) = data.as_object_mut()
        && let Some(conn) = obj.get(field).cloned()
    {
        obj.insert(field.to_string(), wrap_connection(conn));
    }
    data
}

// ── Valid fields per typed GraphQL object ────────────────────────────────────
//
// The `*_VALID_FIELDS`/`*_COMPOSITE_FIELDS` schema-fact data (and
// `escape_gql_string`/`gql_string_list_literal`/`unwrap_ticker_field`/
// `unwrap_field`) live in `finance_query_server::graphql::fields`, shared with
// the REST layer (`server/src/main.rs`) so the two transports can't drift on
// what a GraphQL type's valid field names are. Only `*_DEFAULT_FIELDS` below stay local to this file:
// MCP's curated "when `fields` is omitted" policy, deliberately smaller than
// REST's (which defaults to everything) to keep responses small for an LLM
// context window.

/// Curated default field set for MCP `get_chart` when `fields` is omitted.
pub const GQL_CHART_DEFAULT_FIELDS: &[&str] = &["symbol", "meta", "candles"];

/// Full field set for `GqlChartMeta` (used as default sub-selection).
pub const GQL_CHART_META_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "currency",
    "regularMarketPrice",
    "previousClose",
    "fiftyTwoWeekHigh",
    "fiftyTwoWeekLow",
    "regularMarketDayHigh",
    "regularMarketDayLow",
    "regularMarketVolume",
    "exchangeName",
    "dataGranularity",
    "range",
];

/// Minimal default field set for candles (price + volume only).
pub const GQL_CANDLE_DEFAULT_FIELDS: &[&str] =
    &["timestamp", "open", "high", "low", "close", "volume"];

/// Curated default field set for MCP `get_news` when `fields` is omitted.
pub const GQL_NEWS_DEFAULT_FIELDS: &[&str] =
    &["title", "link", "source", "publishedAt", "sentiment"];

/// Curated default field set for MCP `get_feeds` when `fields` is omitted.
pub const GQL_FEEDS_DEFAULT_FIELDS: &[&str] = &["title", "link", "publishedAt", "source"];

/// Default field set for MCP `get_trending`. All 4 fields, since the type is
/// already tiny (unlike quote/chart there's no bloat to curate away).
pub const GQL_TRENDING_DEFAULT_FIELDS: &[&str] = GQL_TRENDING_VALID_FIELDS;

/// Curated default field set for MCP `get_spark`, close prices + timestamps
/// only; `meta` is the whole non-sparkline payload, dropped by default.
pub const GQL_SPARK_DEFAULT_FIELDS: &[&str] = &["symbol", "timestamps", "closes"];

/// Default fields for MCP `get_market_summary`/`get_fear_and_greed`, both
/// tiny types with no bloat to curate away.
pub const GQL_MARKET_SUMMARY_DEFAULT_FIELDS: &[&str] = GQL_MARKET_SUMMARY_VALID_FIELDS;
pub const GQL_FEAR_AND_GREED_DEFAULT_FIELDS: &[&str] = GQL_FEAR_AND_GREED_VALID_FIELDS;

/// Default fields for MCP `search`: quotes/news are the primary payload;
/// count/totalTime metadata is dropped by default to keep responses small.
pub const GQL_SEARCH_RESULTS_DEFAULT_FIELDS: &[&str] = &["quotes", "news"];

/// Default fields for MCP `lookup`: the quote list is the whole point.
pub const GQL_LOOKUP_RESULTS_DEFAULT_FIELDS: &[&str] = &["quotes"];

/// Default fields for MCP `screener`: the quote list; per-quote-item
/// fields are always fully expanded (no sub-selection below `quotes`, same
/// as REST) since `ScreenerQuote` items are the whole point of the call.
pub const GQL_SCREENER_RESULTS_DEFAULT_FIELDS: &[&str] = &["quotes"];

/// Default fields for MCP `custom_screener`: the rows and the paging counters.
pub const GQL_CUSTOM_SCREENER_DEFAULT_FIELDS: &[&str] = &["rows", "total", "offset", "size"];

/// Default fields for MCP `get_dividends`.
pub const GQL_DIVIDENDS_DEFAULT_FIELDS: &[&str] = &["dividends", "analytics"];

/// Default fields for MCP `get_splits` (all fields; splits are small).
pub const GQL_SPLIT_DEFAULT_FIELDS: &[&str] = &["timestamp", "numerator", "denominator", "ratio"];

/// Valid fields for `GqlRiskSummary`.
pub const GQL_RISK_VALID_FIELDS: &[&str] = &[
    "var95",
    "var99",
    "parametricVar95",
    "cvar95",
    "cvar99",
    "parametricCvar95",
    "omegaRatio",
    "kellyCriterion",
    "sharpeRatio",
    "sortinoRatio",
    "calmarRatio",
    "beta",
    "maxDrawdown",
    "maxDrawdownRecoveryPeriods",
    "ulcerIndexPercent",
    "informationRatio",
    "trackingError",
];

/// Default fields for MCP `get_risk` (all fields; risk summary is tiny).
pub const GQL_RISK_DEFAULT_FIELDS: &[&str] = GQL_RISK_VALID_FIELDS;

// ── Holders (6 GraphQL fields, each a structurally distinct type) ───────────
//
// Every holders type's top-level VALID_FIELDS, plus (where a top-level field
// is itself composite, a list of objects) its required nested sub-selection.
// `holder_type` (analysis.rs) selects WHICH of these 6 to query; `fields`
// selects among that type's own top-level fields.

pub const GQL_MAJOR_HOLDERS_DEFAULT_FIELDS: &[&str] = GQL_MAJOR_HOLDERS_VALID_FIELDS;
pub const GQL_INSTITUTIONAL_HOLDERS_DEFAULT_FIELDS: &[&str] =
    GQL_INSTITUTIONAL_HOLDERS_VALID_FIELDS;
pub const GQL_MUTUAL_FUND_HOLDERS_DEFAULT_FIELDS: &[&str] = GQL_MUTUAL_FUND_HOLDERS_VALID_FIELDS;
pub const GQL_INSIDER_TRANSACTIONS_DEFAULT_FIELDS: &[&str] = GQL_INSIDER_TRANSACTIONS_VALID_FIELDS;
pub const GQL_INSIDER_PURCHASES_DEFAULT_FIELDS: &[&str] = GQL_INSIDER_PURCHASES_VALID_FIELDS;
pub const GQL_INSIDER_ROSTER_DEFAULT_FIELDS: &[&str] = GQL_INSIDER_ROSTER_VALID_FIELDS;

/// (GraphQL field name, VALID fields, DEFAULT fields, composite sub-field map).
pub type TypeSpec = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
);

/// Per-holder-type spec, keyed by GraphQL field name.
pub const HOLDER_TYPE_SPECS: &[TypeSpec] = &[
    (
        "majorHolders",
        GQL_MAJOR_HOLDERS_VALID_FIELDS,
        GQL_MAJOR_HOLDERS_DEFAULT_FIELDS,
        &[],
    ),
    (
        "institutionalHolders",
        GQL_INSTITUTIONAL_HOLDERS_VALID_FIELDS,
        GQL_INSTITUTIONAL_HOLDERS_DEFAULT_FIELDS,
        &[("ownershipList", GQL_OWNER_FIELDS)],
    ),
    (
        "mutualFundHolders",
        GQL_MUTUAL_FUND_HOLDERS_VALID_FIELDS,
        GQL_MUTUAL_FUND_HOLDERS_DEFAULT_FIELDS,
        &[("ownershipList", GQL_OWNER_FIELDS)],
    ),
    (
        "insiderTransactions",
        GQL_INSIDER_TRANSACTIONS_VALID_FIELDS,
        GQL_INSIDER_TRANSACTIONS_DEFAULT_FIELDS,
        &[("transactions", GQL_INSIDER_TRANSACTIONS_COMPOSITE)],
    ),
    (
        "insiderPurchases",
        GQL_INSIDER_PURCHASES_VALID_FIELDS,
        GQL_INSIDER_PURCHASES_DEFAULT_FIELDS,
        &[],
    ),
    (
        "insiderRoster",
        GQL_INSIDER_ROSTER_VALID_FIELDS,
        GQL_INSIDER_ROSTER_DEFAULT_FIELDS,
        &[("holders", GQL_INSIDER_ROSTER_COMPOSITE)],
    ),
];

// ── Analysis (4 GraphQL fields, each a structurally distinct type) ─────────

pub const GQL_RECOMMENDATION_TREND_DEFAULT_FIELDS: &[&str] = GQL_RECOMMENDATION_TREND_VALID_FIELDS;
pub const GQL_GRADING_HISTORY_DEFAULT_FIELDS: &[&str] = GQL_GRADING_HISTORY_VALID_FIELDS;
pub const GQL_EARNINGS_ESTIMATE_DEFAULT_FIELDS: &[&str] = GQL_EARNINGS_ESTIMATE_VALID_FIELDS;
pub const GQL_EARNINGS_HISTORY_DEFAULT_FIELDS: &[&str] = GQL_EARNINGS_HISTORY_VALID_FIELDS;

/// Per-analysis-type (top-level field name -> (VALID, DEFAULT, composite sub-field map)).
pub const ANALYSIS_TYPE_SPECS: &[TypeSpec] = &[
    (
        "recommendationTrend",
        GQL_RECOMMENDATION_TREND_VALID_FIELDS,
        GQL_RECOMMENDATION_TREND_DEFAULT_FIELDS,
        &[("trend", GQL_RECOMMENDATION_TREND_COMPOSITE)],
    ),
    (
        "gradingHistory",
        GQL_GRADING_HISTORY_VALID_FIELDS,
        GQL_GRADING_HISTORY_DEFAULT_FIELDS,
        &[("history", GQL_GRADING_HISTORY_COMPOSITE)],
    ),
    (
        "earningsEstimate",
        GQL_EARNINGS_ESTIMATE_VALID_FIELDS,
        GQL_EARNINGS_ESTIMATE_DEFAULT_FIELDS,
        &[("trend", GQL_EARNINGS_ESTIMATE_COMPOSITE)],
    ),
    (
        "earningsHistory",
        GQL_EARNINGS_HISTORY_VALID_FIELDS,
        GQL_EARNINGS_HISTORY_DEFAULT_FIELDS,
        &[("history", GQL_EARNINGS_HISTORY_COMPOSITE)],
    ),
];

// ── Company profile / earnings surprises / earnings transcript ─────────────
//
// Each is a single fixed ticker-scoped field (not selected via a type-dispatch
// enum like `AnalysisType`), so they get their own MCP tool rather than a
// `TypeSpec` table entry.

pub const GQL_COMPANY_PROFILE_DEFAULT_FIELDS: &[&str] = GQL_COMPANY_PROFILE_VALID_FIELDS;
pub const GQL_EARNINGS_SURPRISES_DEFAULT_FIELDS: &[&str] = GQL_EARNINGS_SURPRISES_VALID_FIELDS;
pub const GQL_EARNINGS_TRANSCRIPT_DEFAULT_FIELDS: &[&str] = GQL_EARNINGS_TRANSCRIPT_VALID_FIELDS;
pub const GQL_RATING_CONSENSUS_DEFAULT_FIELDS: &[&str] = GQL_RATING_CONSENSUS_VALID_FIELDS;
pub const GQL_PRICE_TARGET_CONSENSUS_DEFAULT_FIELDS: &[&str] =
    GQL_PRICE_TARGET_CONSENSUS_VALID_FIELDS;
pub const GQL_ETF_PROFILE_DEFAULT_FIELDS: &[&str] = GQL_ETF_PROFILE_VALID_FIELDS;

/// Default fields for MCP `get_congressional_trades`/`get_fails_to_deliver`
/// (all fields; both types are tiny).
pub const GQL_CONGRESSIONAL_TRADE_DEFAULT_FIELDS: &[&str] = GQL_CONGRESSIONAL_TRADE_VALID_FIELDS;
pub const GQL_FAIL_TO_DELIVER_DEFAULT_FIELDS: &[&str] = GQL_FAIL_TO_DELIVER_VALID_FIELDS;
pub const GQL_FILING_SECTION_DEFAULT_FIELDS: &[&str] = GQL_FILING_SECTION_VALID_FIELDS;
pub const GQL_COMMODITY_QUOTE_DEFAULT_FIELDS: &[&str] = GQL_COMMODITY_QUOTE_VALID_FIELDS;
pub const GQL_FUTURES_QUOTE_DEFAULT_FIELDS: &[&str] = GQL_FUTURES_QUOTE_VALID_FIELDS;
pub const GQL_FOREX_QUOTE_DEFAULT_FIELDS: &[&str] = GQL_FOREX_QUOTE_VALID_FIELDS;
pub const GQL_INDEX_CONSTITUENT_DEFAULT_FIELDS: &[&str] = GQL_INDEX_CONSTITUENT_VALID_FIELDS;
pub const GQL_RISK_FACTOR_DEFAULT_FIELDS: &[&str] = GQL_RISK_FACTOR_VALID_FIELDS;
pub const GQL_PRESS_RELEASE_DEFAULT_FIELDS: &[&str] = GQL_PRESS_RELEASE_VALID_FIELDS;

/// Build a `<gqlField> { ... }` selection set for a holders/analysis type,
/// expanding any composite top-level field with its required nested
/// sub-selection (bare composite fields are invalid GraphQL).
pub fn build_type_spec_selection(
    fields: Option<&[String]>,
    valid_fields: &[&str],
    default_fields: &[&str],
    composite_fields: &[(&str, &str)],
) -> String {
    let mut chosen: Vec<&str> = match fields {
        Some(fs) if !fs.is_empty() => fs
            .iter()
            .map(|f| f.trim())
            .filter(|f| valid_fields.contains(f))
            .collect(),
        _ => default_fields.to_vec(),
    };
    // Every requested name was unknown: fall back to the curated defaults
    // rather than emitting an empty (syntactically invalid) GraphQL selection.
    if chosen.is_empty() {
        chosen = default_fields.to_vec();
    }
    let mut selected = String::from("{ ");
    for f in chosen {
        selected.push_str(f);
        if let Some((_, nested)) = composite_fields.iter().find(|(n, _)| *n == f) {
            selected.push(' ');
            selected.push_str(nested);
        }
        selected.push(' ');
    }
    selected.push('}');
    selected
}

/// Default fields for MCP `get_indicators` (all fields; indicators are flat).
pub const GQL_INDICATORS_DEFAULT_FIELDS: &[&str] = GQL_INDICATORS_VALID_FIELDS;

/// Curated default field set for MCP `get_quote` when `fields` is omitted.
///
/// Target: comfortably under ~10 K tokens for a typical quote response,
/// covering the most commonly useful fields an AI agent will want.
pub const GQL_QUOTE_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "regularMarketPrice",
    "regularMarketChange",
    "regularMarketChangePercent",
    "regularMarketTime",
    "shortName",
    "longName",
    "exchange",
    "quoteType",
    "currency",
    "marketState",
    "marketCap",
    "regularMarketVolume",
    "regularMarketDayHigh",
    "regularMarketDayLow",
    "regularMarketOpen",
    "regularMarketPreviousClose",
    "fiftyTwoWeekHigh",
    "fiftyTwoWeekLow",
    "forwardPe",
    "trailingPe",
    "beta",
    "dividendYield",
    "sector",
    "industry",
];

/// Default field set for MCP `get_quote` with several symbols. Drops the fields
/// Yahoo's batch endpoint never carries (`beta`, `sector`, `industry`).
pub const GQL_QUOTE_BATCH_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "regularMarketPrice",
    "regularMarketChange",
    "regularMarketChangePercent",
    "regularMarketTime",
    "shortName",
    "longName",
    "exchange",
    "quoteType",
    "currency",
    "marketState",
    "marketCap",
    "regularMarketVolume",
    "regularMarketDayHigh",
    "regularMarketDayLow",
    "regularMarketOpen",
    "regularMarketPreviousClose",
    "fiftyTwoWeekHigh",
    "fiftyTwoWeekLow",
    "forwardPe",
    "trailingPe",
    "dividendYield",
];

// ── EDGAR company facts (GqlFactConcept sub-field selection) ───────────────

pub const GQL_EDGAR_FACTS_DEFAULT_FIELDS: &[&str] = &["concept", "unit", "dataPoints"];

// ── Transcripts ──────────────────────────────────────────────────────────────

/// Fields selectable on `get_transcripts`: the flat transcript fields plus the
/// paginated `paragraphs` connection.
pub const GQL_TRANSCRIPT_VALID_FIELDS: &[&str] = &[
    "symbol",
    "quarter",
    "year",
    "date",
    "title",
    "url",
    "text",
    "paragraphs",
];

/// Default fields: paragraphs stand in for the whole-call `text` blob, which
/// can run tens of thousands of tokens.
pub const GQL_TRANSCRIPT_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "quarter",
    "year",
    "date",
    "title",
    "url",
    "paragraphs",
];

// ── Sector / Industry (market-wide, top-level QueryRoot fields) ────────────
//
// Both are large composite objects (overview/performance/benchmark/several
// top-N lists), so every composite top-level field is always expanded with
// ALL of its own sub-fields when selected (no deep configurability below the
// first composite boundary, consistent with every other domain in this file).

pub const GQL_SECTOR_DEFAULT_FIELDS: &[&str] = GQL_SECTOR_VALID_FIELDS;
pub const GQL_MARKET_SECTOR_PERFORMANCE_DEFAULT_FIELDS: &[&str] =
    GQL_MARKET_SECTOR_PERFORMANCE_VALID_FIELDS;
pub const GQL_MARKET_SECTOR_PE_DEFAULT_FIELDS: &[&str] = GQL_MARKET_SECTOR_PE_VALID_FIELDS;
pub const GQL_INDUSTRY_DEFAULT_FIELDS: &[&str] = GQL_INDUSTRY_VALID_FIELDS;

// ── `fields`/`metrics`/`concepts` CSV param parsing ──────────────────────────

/// Parse a comma-separated tool param (`fields`, `metrics`, `concepts`, ...)
/// into a trimmed, non-empty list. `None` stays `None` (caller didn't ask).
pub fn parse_fields(csv: Option<String>) -> Option<Vec<String>> {
    csv.map(|f| {
        f.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    })
}

// ── Selection-set building (Mechanism A) ─────────────────────────────────────

/// Build a GraphQL selection-set string from a list of requested field names.
///
/// Each name is validated against `valid_fields`. Unknown fields are silently
/// skipped (the caller gets exactly what was asked for and validated). The
/// result is always wrapped in `{ ... }`.
///
/// Because we only interpolate strings that passed exact-match against our own
/// compile-time `&[&str]` allow-list, this is safe against GraphQL injection.
pub fn build_selection(fields: &[String], valid_fields: &[&str]) -> String {
    let mut selected = String::from("{ ");
    for f in fields {
        let f = f.trim();
        if !f.is_empty() && valid_fields.contains(&f) {
            selected.push_str(f);
            selected.push(' ');
        }
    }
    selected.push('}');
    selected
}

/// Build a selection set from explicit fields, falling back to `default_fields`
/// when `fields` is `None`, empty, or matches no `valid_fields` entry (an
/// empty selection set is invalid GraphQL syntax, so a caller typo must fall
/// back rather than produce a hard parse error).
pub fn build_selection_or_default(
    fields: Option<&[String]>,
    valid_fields: &[&str],
    default_fields: &[&str],
) -> String {
    let selection = fields
        .filter(|fs| !fs.is_empty())
        .map(|fs| build_selection(fs, valid_fields));
    match selection {
        Some(sel) if sel != "{ }" => sel,
        _ => build_selection_all(default_fields),
    }
}

fn build_selection_all(fields: &[&str]) -> String {
    let mut selected = String::from("{ ");
    for f in fields {
        selected.push_str(f);
        selected.push(' ');
    }
    selected.push('}');
    selected
}

/// Build a selection set that expands `union_field` into `union_selection`
/// (a union type's inline-fragment set) when requested, prefixed by whichever
/// `leading_scalars` were also requested. Falls back to a flat selection when
/// `union_field` isn't requested.
pub fn build_union_selection(
    fields: Option<&[String]>,
    valid_fields: &[&str],
    union_field: &str,
    leading_scalars: &[&str],
    union_selection: &str,
) -> String {
    let chosen: Vec<&str> = match fields {
        Some(fs) if !fs.is_empty() => fs
            .iter()
            .map(|f| f.trim())
            .filter(|f| valid_fields.contains(f))
            .collect(),
        _ => valid_fields.to_vec(),
    };
    if !chosen.contains(&union_field) {
        return build_selection_all(&chosen);
    }
    let mut sel = String::from("{ ");
    for f in leading_scalars {
        if chosen.contains(f) {
            sel.push_str(f);
            sel.push(' ');
        }
    }
    sel.push_str(union_field);
    sel.push(' ');
    sel.push_str(union_selection);
    sel.push_str(" }");
    sel
}

// ── GraphQL → MCP error mapping (Mechanism B) ────────────────────────────────

/// Map `async_graphql::Response::errors` to an `McpError`.
///
/// An error with a `status` extension (set by `to_gql_error` and the resolver
/// helpers) is a caller mistake only when its `code` is `BAD_REQUEST` or
/// `NOT_FOUND` (an unknown symbol): the status alone can't tell, since an
/// upstream HTTP 400 or 404 arrives as `SERVER_ERROR`. Everything else with a
/// status is an internal error, message passthrough either way.
///
/// Errors without a `status` extension (pure GraphQL-layer: parse failure,
/// unknown field, depth/complexity limit exceeded) are mapped to
/// `McpError::invalid_params`.
pub fn gql_errors_to_mcp(errors: &[async_graphql::ServerError]) -> McpError {
    let extension = |e: &async_graphql::ServerError, key: &str| {
        e.extensions.as_ref().and_then(|ext| ext.get(key).cloned())
    };
    let caller_fault = errors.iter().all(|e| {
        extension(e, "status").is_none()
            || matches!(
                extension(e, "code"),
                Some(async_graphql::Value::String(code)) if code == "BAD_REQUEST" || code == "NOT_FOUND"
            )
    });
    let msg: String = errors
        .iter()
        .map(|e| e.message.as_str())
        .collect::<Vec<_>>()
        .join("; ");

    if caller_fault {
        invalid_params(msg)
    } else {
        McpError::internal_error(msg, None)
    }
}

/// Execute a schema query and unwrap the top-level `data` key.
///
/// On error, maps via `gql_errors_to_mcp`. On success but with empty data
/// (unexpected), returns an internal error.
pub async fn execute_query(
    schema: &async_graphql::Schema<
        finance_query_server::graphql::query::QueryRoot,
        async_graphql::EmptyMutation,
        finance_query_server::graphql::subscription::SubscriptionRoot,
    >,
    query: &str,
    variables: async_graphql::Variables,
) -> Result<serde_json::Value, McpError> {
    let response: Response = finance_query_server::graphql::execute(
        schema,
        async_graphql::Request::new(query).variables(variables),
    )
    .await;

    if !response.errors.is_empty() {
        return Err(gql_errors_to_mcp(&response.errors));
    }

    response.data.into_json().map_err(|e| {
        McpError::internal_error(format!("Failed to serialize GraphQL response: {e}"), None)
    })
}

// ── Tests ────────────────────────────────────────────────────────────────────

// ── Short-sale, grading, compensation and trailing-twelve-month ─────────────

pub const GQL_SHORT_VOLUME_DEFAULT_FIELDS: &[&str] =
    &["date", "shortVolume", "shortExemptVolume", "totalVolume"];

pub const GQL_GRADING_ACTION_DEFAULT_FIELDS: &[&str] =
    &["date", "gradingCompany", "previousGrade", "newGrade"];

pub const GQL_PRICE_TARGET_SUMMARY_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "lastMonthCount",
    "lastMonthAvg",
    "lastQuarterCount",
    "lastQuarterAvg",
    "allTimeCount",
    "allTimeAvg",
];

pub const GQL_EXECUTIVE_COMPENSATION_DEFAULT_FIELDS: &[&str] = &[
    "nameAndPosition",
    "year",
    "salary",
    "bonus",
    "stockAward",
    "optionAward",
    "total",
];

/// 43 fields is more context than a headline answer needs, so the default is
/// the valuation, return and leverage metrics an agent asks for first.
pub const GQL_KEY_METRICS_TTM_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "marketCap",
    "enterpriseValue",
    "evToSales",
    "evToEbitda",
    "netDebtToEbitda",
    "currentRatio",
    "returnOnEquity",
    "returnOnInvestedCapital",
    "earningsYield",
    "freeCashFlowYield",
    "workingCapital",
];

/// Same reasoning as the key metrics default, against 62 fields.
pub const GQL_RATIOS_TTM_DEFAULT_FIELDS: &[&str] = &[
    "symbol",
    "grossProfitMargin",
    "operatingProfitMargin",
    "netProfitMargin",
    "currentRatio",
    "quickRatio",
    "debtToEquityRatio",
    "interestCoverageRatio",
    "priceToEarningsRatio",
    "priceToBookRatio",
    "priceToSalesRatio",
    "dividendYield",
];

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::ErrorCode;

    fn server_error(message: &str, code_status: Option<(&str, i32)>) -> async_graphql::ServerError {
        let mut err = async_graphql::ServerError::new(message, None);
        if let Some((code, status)) = code_status {
            let mut ext = async_graphql::ErrorExtensionValues::default();
            ext.set("code", code);
            ext.set("status", status);
            err.extensions = Some(ext);
        }
        err
    }

    #[test]
    fn a_validation_error_is_invalid_params() {
        let err = gql_errors_to_mcp(&[server_error("Invalid sector", Some(("BAD_REQUEST", 400)))]);
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn an_unknown_symbol_is_invalid_params() {
        let err = gql_errors_to_mcp(&[server_error("Symbol not found", Some(("NOT_FOUND", 404)))]);
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    #[test]
    fn an_upstream_404_is_an_internal_error() {
        let err = gql_errors_to_mcp(&[server_error("upstream", Some(("SERVER_ERROR", 404)))]);
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
    }

    #[test]
    fn an_upstream_400_is_an_internal_error() {
        let err = gql_errors_to_mcp(&[server_error("upstream", Some(("SERVER_ERROR", 400)))]);
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
    }

    #[test]
    fn a_non_validation_status_is_an_internal_error() {
        let err = gql_errors_to_mcp(&[server_error("upstream down", Some(("BAD_GATEWAY", 502)))]);
        assert_eq!(err.code, ErrorCode::INTERNAL_ERROR);
    }

    #[test]
    fn an_error_without_status_is_invalid_params() {
        let err = gql_errors_to_mcp(&[server_error("parse error", None)]);
        assert_eq!(err.code, ErrorCode::INVALID_PARAMS);
    }

    fn fields(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn build_selection_includes_exactly_the_requested_valid_fields() {
        let requested = fields(&["symbol", "shortName"]);
        let selection = build_selection(&requested, GQL_TRENDING_VALID_FIELDS);

        assert!(selection.contains("symbol"));
        assert!(selection.contains("shortName"));
        assert!(!selection.contains("regularMarketPrice"));
        assert!(!selection.contains("regularMarketChangePercent"));
    }

    #[test]
    fn build_selection_drops_unknown_field_names() {
        let requested = fields(&["symbol", "bogusField"]);
        let selection = build_selection(&requested, GQL_TRENDING_VALID_FIELDS);

        assert!(selection.contains("symbol"));
        assert!(!selection.contains("bogusField"));
    }

    #[test]
    fn build_selection_drops_injection_shaped_strings() {
        // Neither string exact-matches an entry in VALID_FIELDS, so both are
        // dropped rather than spliced into the query text verbatim.
        let requested = fields(&["\") { __schema", "price __typename"]);
        let selection = build_selection(&requested, GQL_TRENDING_VALID_FIELDS);

        assert_eq!(selection, "{ }");
        assert!(!selection.contains("__schema"));
        assert!(!selection.contains("__typename"));
    }

    #[test]
    fn build_selection_or_default_uses_valid_requested_fields() {
        let requested = fields(&["symbol"]);
        let selection = build_selection_or_default(
            Some(&requested),
            GQL_TRENDING_VALID_FIELDS,
            GQL_TRENDING_DEFAULT_FIELDS,
        );

        assert_eq!(selection, "{ symbol }");
    }

    #[test]
    fn build_selection_or_default_falls_back_when_fields_is_none() {
        let selection = build_selection_or_default(
            None,
            GQL_TRENDING_VALID_FIELDS,
            GQL_TRENDING_DEFAULT_FIELDS,
        );

        for f in GQL_TRENDING_DEFAULT_FIELDS {
            assert!(selection.contains(f));
        }
    }

    #[test]
    fn build_selection_or_default_falls_back_when_fields_is_empty() {
        let empty: Vec<String> = Vec::new();
        let selection = build_selection_or_default(
            Some(&empty),
            GQL_TRENDING_VALID_FIELDS,
            GQL_TRENDING_DEFAULT_FIELDS,
        );

        for f in GQL_TRENDING_DEFAULT_FIELDS {
            assert!(selection.contains(f));
        }
    }

    #[test]
    fn batch_quote_default_fields_are_valid_and_skip_batch_only_nulls() {
        for f in GQL_QUOTE_BATCH_DEFAULT_FIELDS {
            assert!(GQL_QUOTE_VALID_FIELDS.contains(f), "{f}");
        }
        for f in ["beta", "sector", "industry"] {
            assert!(!GQL_QUOTE_BATCH_DEFAULT_FIELDS.contains(&f));
        }
    }

    #[test]
    fn build_selection_or_default_drops_unknown_fields_from_requested_list() {
        let requested = fields(&["symbol", "__schema"]);
        let selection = build_selection_or_default(
            Some(&requested),
            GQL_QUOTE_VALID_FIELDS,
            GQL_QUOTE_DEFAULT_FIELDS,
        );

        assert_eq!(selection, "{ symbol }");
    }

    #[test]
    fn build_selection_or_default_falls_back_when_every_requested_field_is_unknown() {
        // Regression: previously produced a bare "{ }", which is invalid
        // GraphQL syntax and surfaced as a confusing parser error to callers.
        let requested = fields(&["bogus1", "bogus2"]);
        let selection = build_selection_or_default(
            Some(&requested),
            GQL_QUOTE_VALID_FIELDS,
            GQL_QUOTE_DEFAULT_FIELDS,
        );

        assert_ne!(selection, "{ }");
        for f in GQL_QUOTE_DEFAULT_FIELDS {
            assert!(selection.contains(f));
        }
    }

    #[test]
    fn wrap_connection_reshapes_edges_node_into_items_and_page_info() {
        let canned = serde_json::json!({
            "edges": [
                {"node": {"symbol": "AAPL"}},
                {"node": {"symbol": "MSFT"}},
            ],
            "pageInfo": {"hasNextPage": true, "endCursor": "abc123"},
        });

        let wrapped = wrap_connection(canned);

        assert_eq!(
            wrapped["items"],
            serde_json::json!([{"symbol": "AAPL"}, {"symbol": "MSFT"}])
        );
        assert_eq!(wrapped["pageInfo"]["hasNextPage"], true);
        assert_eq!(wrapped["pageInfo"]["endCursor"], "abc123");
    }

    #[test]
    fn wrap_connection_handles_an_empty_page() {
        let canned = serde_json::json!({
            "edges": [],
            "pageInfo": {"hasNextPage": false, "endCursor": null},
        });

        let wrapped = wrap_connection(canned);

        assert_eq!(wrapped["items"], serde_json::json!([]));
        assert_eq!(wrapped["pageInfo"]["hasNextPage"], false);
    }

    #[test]
    fn wrap_nested_connection_only_reshapes_the_named_field() {
        let canned = serde_json::json!({
            "symbol": "AAPL",
            "dividends": {
                "edges": [{"node": {"amount": 0.24}}],
                "pageInfo": {"hasNextPage": false, "endCursor": "xyz"},
            },
        });

        let wrapped = wrap_nested_connection(canned, "dividends");

        assert_eq!(wrapped["symbol"], "AAPL");
        assert_eq!(
            wrapped["dividends"]["items"],
            serde_json::json!([{"amount": 0.24}])
        );
        assert_eq!(wrapped["dividends"]["pageInfo"]["endCursor"], "xyz");
    }

    #[test]
    fn wrap_nested_connection_is_a_no_op_when_the_field_is_absent() {
        let canned = serde_json::json!({"symbol": "AAPL"});

        let wrapped = wrap_nested_connection(canned.clone(), "dividends");

        assert_eq!(wrapped, canned);
    }

    #[test]
    fn build_type_spec_selection_falls_back_when_every_requested_field_is_unknown() {
        let requested = fields(&["bogus1", "bogus2"]);
        let selection = build_type_spec_selection(
            Some(&requested),
            GQL_RECOMMENDATION_TREND_VALID_FIELDS,
            GQL_RECOMMENDATION_TREND_DEFAULT_FIELDS,
            &[("trend", GQL_RECOMMENDATION_TREND_COMPOSITE)],
        );

        assert_ne!(selection, "{ }");
        for f in GQL_RECOMMENDATION_TREND_DEFAULT_FIELDS {
            assert!(selection.contains(f));
        }
    }
}
