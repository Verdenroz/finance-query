//! GraphQL `QueryRoot`: top-level query fields.
//!
//! Split into several `MergedObject` pieces (and `GqlTicker` likewise into
//! several ticker-scoped pieces) instead of one giant `#[Object]`/
//! `#[ComplexObject]` impl. async-graphql's derive macros compile every field
//! on a type into a single dispatch fn, so its stack frame is sized for the
//! union of all fields. Keeping each piece to a handful of fields keeps that
//! frame small regardless of how large the schema grows overall.

mod root_backtest;
mod root_batch;
mod root_commodities;
mod root_discovery;
mod root_market;
mod root_metadata;
mod ticker_analysis;
mod ticker_core;
mod ticker_events;
mod ticker_filings;
mod ticker_fundamentals_extra;
mod ticker_fundamentals_ttm;
mod ticker_holders;

use async_graphql::MergedObject;

use root_backtest::RootBacktestQuery;
use root_batch::RootBatchQuery;
use root_commodities::RootCommodityQuery;
use root_discovery::RootDiscoveryQuery;
use root_market::RootMarketQuery;
use root_metadata::RootMetadataQuery;
use ticker_analysis::TickerAnalysisQuery;
use ticker_core::TickerCoreQuery;
use ticker_events::TickerEventsQuery;
use ticker_filings::TickerFilingsQuery;
use ticker_fundamentals_extra::TickerFundamentalsExtraQuery;
use ticker_fundamentals_ttm::TickerFundamentalsTtmQuery;
use ticker_holders::TickerHoldersQuery;

use super::error::bad_request;
use super::types::{batch::GqlBatchError, options::GqlOptions};
use crate::limits::NO_SYMBOLS;

/// Normalize a GraphQL `lang` argument to a canonical translation target.
fn resolve_gql_lang(lang: Option<&str>) -> Option<String> {
    crate::lang::resolve_lang(lang, &axum::http::HeaderMap::new())
}

/// Pull the `errors: {symbol: {category, message}}` map every batch service response
/// carries (see `define_batch_response!` in the library) into the shared
/// `GqlBatchError` list every batch root field returns alongside its results.
fn extract_batch_errors(json: &serde_json::Value, symbols: &[String]) -> Vec<GqlBatchError> {
    let errors = json
        .get("errors")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    order_by_input(errors, symbols)
        .into_iter()
        .map(|(symbol, error)| {
            let message = match serde_json::from_value::<finance_query::SymbolError>(error) {
                Ok(e) => super::error::client_symbol_message(&e),
                Err(e) => {
                    tracing::warn!("Unreadable batch error for {symbol}: {e}");
                    "Request failed".to_string()
                }
            };
            GqlBatchError { symbol, message }
        })
        .collect()
}

/// Trim each symbol and drop blanks, as REST does, refusing a list left empty
/// or an entry holding a comma before anything is fetched or cached.
fn require_symbols(symbols: Vec<String>) -> async_graphql::Result<Vec<String>> {
    let symbols = non_blank(Some(symbols)).ok_or_else(|| bad_request(NO_SYMBOLS))?;
    match symbols.iter().find(|s| s.contains(',')) {
        Some(symbol) => Err(bad_request(format!(
            "symbol `{symbol}` must not contain a comma"
        ))),
        None => Ok(symbols),
    }
}

/// Trim a symbol argument, refusing a blank one before anything is fetched or
/// cached.
fn require_symbol(symbol: String) -> async_graphql::Result<String> {
    match symbol.trim() {
        "" => Err(bad_request(NO_SYMBOLS)),
        trimmed => Ok(trimmed.to_string()),
    }
}

/// A list argument holding only blanks counts as omitted, as on REST.
fn non_blank(list: Option<Vec<String>>) -> Option<Vec<String>> {
    let list: Vec<String> = list?
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    (!list.is_empty()).then_some(list)
}

/// REST JSON objects are unordered and a cached map keeps the spelling of the
/// request that filled it, so batch resolvers restore the caller's symbol order
/// and spelling here. Symbols the caller did not send sort last.
fn order_by_input(
    map: serde_json::Map<String, serde_json::Value>,
    symbols: &[String],
) -> Vec<(String, serde_json::Value)> {
    let mut entries: Vec<_> = map
        .into_iter()
        .map(|(key, value)| {
            let position = symbols
                .iter()
                .position(|s| *s == key)
                .or_else(|| symbols.iter().position(|s| s.eq_ignore_ascii_case(&key)));
            match position {
                Some(i) => (i, symbols[i].clone(), value),
                None => (usize::MAX, key, value),
            }
        })
        .collect();
    entries.sort_by_key(|(position, ..)| *position);
    entries
        .into_iter()
        .map(|(_, symbol, value)| (symbol, value))
        .collect()
}

/// Convert a library `Options` chain into its GraphQL representation,
/// shared by the single-symbol `options` and batch `optionsBatch` resolvers.
fn build_gql_options(opts: finance_query::Options) -> GqlOptions {
    use super::types::options::GqlOptionContract;

    let to_gql_contract = |c: &finance_query::OptionContract| GqlOptionContract {
        contract_symbol: c.contract_symbol.clone(),
        strike: c.strike,
        currency: c.currency.clone(),
        last_price: c.last_price,
        change: c.change,
        change_percent: c.change_percent,
        volume: c.volume,
        open_interest: c.open_interest,
        bid: c.bid,
        ask: c.ask,
        expiration: c.expiration.map(|date| date.to_string()),
        last_trade_date: c.last_trade_date,
        implied_volatility: c.implied_volatility,
        in_the_money: c.in_the_money,
    };
    let calls = opts.calls().iter().map(to_gql_contract).collect();
    let puts = opts.puts().iter().map(to_gql_contract).collect();
    GqlOptions {
        expiration_dates: opts
            .expiration_dates()
            .into_iter()
            .map(|date| date.to_string())
            .collect(),
        strikes: opts.strikes(),
        calls,
        puts,
    }
}

#[derive(MergedObject, Default)]
pub struct QueryRoot(
    RootBacktestQuery,
    RootBatchQuery,
    RootMarketQuery,
    RootCommodityQuery,
    RootDiscoveryQuery,
    RootMetadataQuery,
);

/// Entry point for per-symbol queries. Actual data fetching happens in each
/// merged piece's resolvers so only requested fields trigger network calls.
#[derive(MergedObject)]
pub struct GqlTicker(
    TickerCoreQuery,
    TickerEventsQuery,
    TickerHoldersQuery,
    TickerAnalysisQuery,
    TickerFilingsQuery,
    TickerFundamentalsExtraQuery,
    TickerFundamentalsTtmQuery,
);

impl GqlTicker {
    pub(crate) fn new(symbol: String) -> Self {
        GqlTicker(
            TickerCoreQuery {
                symbol: symbol.clone(),
            },
            TickerEventsQuery {
                symbol: symbol.clone(),
            },
            TickerHoldersQuery {
                symbol: symbol.clone(),
            },
            TickerAnalysisQuery {
                symbol: symbol.clone(),
            },
            TickerFilingsQuery {
                symbol: symbol.clone(),
            },
            TickerFundamentalsExtraQuery {
                symbol: symbol.clone(),
            },
            TickerFundamentalsTtmQuery { symbol },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_list_argument_counts_as_omitted() {
        let list = |items: &[&str]| Some(items.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(non_blank(list(&[])), None);
        assert_eq!(non_blank(list(&[" ", ""])), None);
        assert_eq!(non_blank(list(&[" a ", ""])), list(&["a"]));
        assert_eq!(non_blank(None), None);
    }

    #[test]
    fn order_by_input_follows_symbols_and_sorts_unknown_last() {
        let map: serde_json::Map<_, _> = ["AAPL", "GOOG", "MSFT", "ZZZ"]
            .into_iter()
            .map(|s| (s.to_string(), serde_json::Value::Null))
            .collect();
        let symbols = ["msft".to_string(), "AAPL".to_string(), "GOOG".to_string()];

        let ordered: Vec<_> = order_by_input(map, &symbols)
            .into_iter()
            .map(|(symbol, _)| symbol)
            .collect();

        assert_eq!(ordered, ["msft", "AAPL", "GOOG", "ZZZ"]);
    }

    #[test]
    fn order_by_input_labels_entries_with_the_callers_spelling() {
        let map: serde_json::Map<_, _> = ["aapl", "msft"]
            .into_iter()
            .map(|s| (s.to_string(), serde_json::Value::Null))
            .collect();
        let symbols = ["AAPL".to_string(), "MSFT".to_string()];

        let ordered: Vec<_> = order_by_input(map, &symbols)
            .into_iter()
            .map(|(symbol, _)| symbol)
            .collect();

        assert_eq!(ordered, ["AAPL", "MSFT"]);
    }

    #[test]
    fn order_by_input_keeps_both_spellings_a_caller_sent() {
        let map: serde_json::Map<_, _> = ["AAPL", "aapl"]
            .into_iter()
            .map(|s| (s.to_string(), serde_json::Value::Null))
            .collect();
        let symbols = ["aapl".to_string(), "AAPL".to_string()];

        let ordered: Vec<_> = order_by_input(map, &symbols)
            .into_iter()
            .map(|(symbol, _)| symbol)
            .collect();

        assert_eq!(ordered, ["aapl", "AAPL"]);
    }

    #[test]
    fn an_unreadable_batch_error_gets_a_generic_message() {
        let json = serde_json::json!({ "errors": { "BAD": { "message": "no category" } } });
        let errors = extract_batch_errors(&json, &["BAD".to_string()]);
        assert_eq!(errors[0].message, "Request failed");
    }

    #[test]
    fn batch_errors_carry_the_callers_spelling() {
        let json = serde_json::json!({ "errors": { "nope": { "category": "not_found", "message": "not found" } } });
        let errors = extract_batch_errors(&json, &["NOPE".to_string()]);
        assert_eq!(errors[0].symbol, "NOPE");
    }
}
