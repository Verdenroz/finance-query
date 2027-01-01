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

use std::collections::HashMap;
use std::future::Future;

use async_graphql::MergedObject;
use finance_query::ticker_key;
use futures_util::FutureExt;
use serde::de::DeserializeOwned;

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

use super::error::{bad_request, exec_gql};
use super::types::{batch::GqlBatchError, options::GqlOptions};
use crate::limits::NO_SYMBOLS;
use crate::services::ServiceResult;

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

/// The entry of `symbols` naming `label`, an exact match winning over one that
/// shares its [`ticker_key`].
fn input_position(symbols: &[String], label: &str) -> Option<usize> {
    symbols
        .iter()
        .position(|s| s == label)
        .or_else(|| symbols.iter().position(|s| same_ticker(s, label)))
}

/// REST JSON objects are unordered and a cached map keeps the spelling of the
/// request that filled it, so batch resolvers restore the caller's symbol order
/// and spelling here: one entry per distinct spelling, matched exactly first,
/// else by [`same_ticker`]. Keys no spelling matches sort last.
fn order_by_input(
    mut map: serde_json::Map<String, serde_json::Value>,
    symbols: &[String],
) -> Vec<(String, serde_json::Value)> {
    let mut spellings: Vec<&String> = Vec::with_capacity(symbols.len());
    for symbol in symbols {
        if !spellings.contains(&symbol) {
            spellings.push(symbol);
        }
    }
    let matched: Vec<(&String, Option<String>)> = spellings
        .into_iter()
        .map(|spelling| {
            let key = map
                .contains_key(spelling.as_str())
                .then(|| spelling.clone())
                .or_else(|| map.keys().find(|k| same_ticker(k, spelling)).cloned());
            (spelling, key)
        })
        .collect();
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for key in matched.iter().filter_map(|(_, key)| key.as_deref()) {
        *uses.entry(key).or_default() += 1;
    }
    let mut entries = Vec::with_capacity(map.len().max(matched.len()));
    for (spelling, key) in &matched {
        let Some(key) = key else { continue };
        let left = uses.entry(key.as_str()).or_default();
        *left -= 1;
        let value = if *left == 0 {
            map.remove(key)
        } else {
            map.get(key).cloned()
        };
        if let Some(value) = value {
            entries.push(((*spelling).clone(), value));
        }
    }
    entries.extend(
        map.into_iter()
            .filter(|(key, _)| !symbols.iter().any(|s| same_ticker(s, key))),
    );
    entries
}

/// `true` when `a` and `b` share a [`ticker_key`]: ASCII case aside, with a
/// preferred share (`TpC`) kept apart from `TPC`.
fn same_ticker(a: &str, b: &str) -> bool {
    a == b || ticker_key(a) == ticker_key(b)
}

/// `order_by_input` for a map of payloads that each carry their own `symbol`.
fn relabel_by_input(
    map: serde_json::Map<String, serde_json::Value>,
    symbols: &[String],
) -> Vec<(String, serde_json::Value)> {
    order_by_input(map, symbols)
        .into_iter()
        .map(|(symbol, payload)| {
            let payload = relabel_symbol(payload, &symbol);
            (symbol, payload)
        })
        .collect()
}

/// A cached payload keeps the spelling of the request that filled it, so
/// resolvers relabel its `field` with the caller's.
fn relabel_field(json: serde_json::Value, field: &str, value: &str) -> serde_json::Value {
    let relabel = |mut item: serde_json::Value| {
        if let Some(serde_json::Value::String(label)) = item.get_mut(field)
            && same_ticker(label, value)
        {
            *label = value.to_string();
        }
        item
    };
    match json {
        serde_json::Value::Array(items) => items.into_iter().map(relabel).collect(),
        item => relabel(item),
    }
}

fn relabel_symbol(json: serde_json::Value, symbol: &str) -> serde_json::Value {
    relabel_field(json, "symbol", symbol)
}

/// `relabel_symbol` for a list whose items name different symbols.
fn relabel_items_by_input(json: serde_json::Value, symbols: &[String]) -> serde_json::Value {
    let relabel = |item: serde_json::Value| {
        let position = item
            .get("symbol")
            .and_then(serde_json::Value::as_str)
            .and_then(|label| input_position(symbols, label));
        match position {
            Some(i) => relabel_symbol(item, &symbols[i]),
            None => item,
        }
    };
    match json {
        serde_json::Value::Array(items) => items.into_iter().map(relabel).collect(),
        item => item,
    }
}

/// `exec_gql` for a payload labelled with the caller's `symbol`.
fn exec_symbol_gql<T, F>(symbol: &str, fut: F) -> impl Future<Output = async_graphql::Result<T>>
where
    T: DeserializeOwned,
    F: Future<Output = ServiceResult>,
{
    exec_labelled_gql("symbol", symbol, fut)
}

/// `exec_gql` for a payload whose `field` carries the caller's `value`.
fn exec_labelled_gql<T, F>(
    field: &str,
    value: &str,
    fut: F,
) -> impl Future<Output = async_graphql::Result<T>>
where
    T: DeserializeOwned,
    F: Future<Output = ServiceResult>,
{
    exec_gql(fut.map(move |result| result.map(|json| relabel_field(json, field, value))))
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

    fn labels(map: &[&str], symbols: &[&str]) -> Vec<String> {
        let map: serde_json::Map<_, _> = map
            .iter()
            .map(|s| (s.to_string(), serde_json::Value::Null))
            .collect();
        let symbols: Vec<String> = symbols.iter().map(|s| s.to_string()).collect();
        order_by_input(map, &symbols)
            .into_iter()
            .map(|(symbol, _)| symbol)
            .collect()
    }

    #[test]
    fn order_by_input_gives_each_casing_an_entry_from_one_payload() {
        assert_eq!(labels(&["AAPL"], &["aapl", "AAPL"]), ["aapl", "AAPL"]);
    }

    #[test]
    fn order_by_input_emits_one_entry_per_distinct_spelling() {
        assert_eq!(labels(&["AAPL", "aapl"], &["AAPL", "AAPL"]), ["AAPL"]);
        assert_eq!(labels(&["AAPL"], &["AAPL", "AAPL"]), ["AAPL"]);
    }

    #[test]
    fn a_preferred_share_never_takes_its_uppercase_tickers_entry() {
        assert_eq!(labels(&["TPC"], &["TpC", "TPC"]), ["TPC"]);
        assert_eq!(labels(&["TPC"], &["TpC"]), ["TPC"]);
        assert_eq!(labels(&["TpC"], &["TPC"]), ["TpC"]);
        assert_eq!(labels(&["AAPL"], &["aapl", "AAPL"]), ["aapl", "AAPL"]);

        let json = serde_json::json!({ "symbol": "TPC" });
        assert_eq!(relabel_symbol(json.clone(), "TpC"), json);
        assert_eq!(
            relabel_symbol(serde_json::json!({ "symbol": "aapl" }), "AAPL"),
            serde_json::json!({ "symbol": "AAPL" })
        );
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

    #[test]
    fn relabel_symbol_uses_the_callers_spelling_on_an_object() {
        let json = serde_json::json!({ "symbol": "aapl", "price": 1.0 });
        assert_eq!(
            relabel_symbol(json, "AAPL"),
            serde_json::json!({ "symbol": "AAPL", "price": 1.0 })
        );
    }

    #[test]
    fn relabel_symbol_labels_every_array_element() {
        let json = serde_json::json!([{ "symbol": "aapl" }, { "symbol": "Aapl" }]);
        assert_eq!(
            relabel_symbol(json, "AAPL"),
            serde_json::json!([{ "symbol": "AAPL" }, { "symbol": "AAPL" }])
        );
    }

    #[test]
    fn relabel_symbol_leaves_another_symbol_alone() {
        let json = serde_json::json!({ "symbol": "MSFT" });
        assert_eq!(relabel_symbol(json.clone(), "AAPL"), json);
    }

    #[test]
    fn relabel_symbol_adds_no_missing_field() {
        for json in [
            serde_json::json!({ "price": 1.0 }),
            serde_json::json!({ "symbol": null }),
            serde_json::json!([{ "price": 1.0 }]),
            serde_json::Value::Null,
        ] {
            assert_eq!(relabel_symbol(json.clone(), "AAPL"), json);
        }
    }

    #[test]
    fn relabel_items_by_input_gives_each_item_the_callers_spelling() {
        let events = serde_json::json!([
            { "symbol": "aapl" }, { "symbol": "MSFT" }, { "symbol": null }, { "symbol": "zzz" }
        ]);
        let symbols = ["AAPL".to_string(), "Msft".to_string()];

        assert_eq!(
            relabel_items_by_input(events, &symbols),
            serde_json::json!([
                { "symbol": "AAPL" }, { "symbol": "Msft" }, { "symbol": null }, { "symbol": "zzz" }
            ])
        );

        let symbols = ["TpC".to_string(), "tpc".to_string()];
        assert_eq!(
            relabel_items_by_input(serde_json::json!([{ "symbol": "TPC" }]), &symbols),
            serde_json::json!([{ "symbol": "tpc" }])
        );
    }

    #[test]
    fn relabel_by_input_gives_each_spelling_its_own_payload_label() {
        let map: serde_json::Map<_, _> = ["AAPL", "aapl"]
            .into_iter()
            .map(|s| (s.to_string(), serde_json::json!({ "symbol": "Aapl" })))
            .collect();
        let symbols = ["aapl".to_string(), "AAPL".to_string()];

        let labels: Vec<_> = relabel_by_input(map, &symbols)
            .into_iter()
            .map(|(_, quote)| quote["symbol"].clone())
            .collect();

        assert_eq!(labels, ["aapl", "AAPL"]);
    }

    #[tokio::test]
    async fn a_series_cached_by_another_spelling_resolves_with_the_callers_id() {
        use super::super::types::fred::GqlMacroSeries;

        for caller in ["GDP", "gdp"] {
            let cached = serde_json::json!({ "id": "Gdp", "observations": [] });
            let series: GqlMacroSeries = exec_labelled_gql("id", caller, async { Ok(cached) })
                .await
                .unwrap();
            assert_eq!(series.id, caller);
        }
    }

    #[tokio::test]
    async fn a_payload_cached_by_another_spelling_resolves_with_the_callers() {
        use super::super::types::recommendation::GqlRecommendation;

        let cached = serde_json::json!({
            "symbol": "aapl",
            "recommendations": [{ "symbol": "msft", "score": 0.5 }],
        });

        for caller in ["AAPL", "aapl"] {
            let cached = cached.clone();
            let rec: GqlRecommendation =
                exec_symbol_gql(caller, async { Ok(cached) }).await.unwrap();
            assert_eq!(rec.symbol, caller);
            assert_eq!(rec.recommendations[0].symbol, "msft");
        }
    }
}
