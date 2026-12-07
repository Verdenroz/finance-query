use super::contract::{Contracts, OptionContract};
use crate::Provider;
use finance_query_derive::Init;
/// Options Response module
///
/// Handles parsing of Yahoo Finance options API responses.
/// These types are internal implementation details and not exposed in the public API.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Response wrapper for options endpoint
///
/// With Yahoo, `Ticker::options(None)` returns the chain for the nearest
/// expiration only; [`expiration_dates`](Self::expiration_dates) lists the
/// others to pass as `Some(timestamp)`. Other providers may load several
/// expirations at once.
///
/// Use `Ticker::options()` to obtain options data; custom providers build it with
/// [`Options::from_contracts`].
#[derive(Debug, Clone, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Options {
    /// Option chain container
    #[doc(hidden)]
    pub option_chain: OptionChainContainer,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
}

/// Container for option chain results
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct OptionChainContainer {
    /// Results array
    pub result: Vec<OptionChainResult>,

    /// Error if any
    pub error: Option<serde_json::Value>,
}

/// Single option chain result
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct OptionChainResult {
    /// Underlying symbol
    pub underlying_symbol: Option<String>,

    /// Available expiration dates (Unix timestamps)
    pub expiration_dates: Option<Vec<i64>>,

    /// Available strike prices
    pub strikes: Option<Vec<f64>>,

    /// Whether has mini options
    pub has_mini_options: Option<bool>,

    /// Quote data
    pub quote: Option<serde_json::Value>,

    /// Options data (array of option chains)
    pub options: Vec<OptionChainData>,
}

/// Option chain data for a specific expiration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[doc(hidden)]
pub struct OptionChainData {
    /// Expiration date (Unix timestamp)
    pub expiration_date: i64,

    /// Whether has mini options
    pub has_mini_options: Option<bool>,

    /// Call options
    pub calls: Option<Vec<OptionContract>>,

    /// Put options
    pub puts: Option<Vec<OptionContract>>,
}

impl Options {
    /// Builds a response from flat contract lists, for providers outside this crate.
    ///
    /// `expiration_dates` is every expiration the provider lists, including ones
    /// with no contracts loaded; when empty, the dates are taken from the
    /// contracts. Contracts are grouped into one chain per `expiration`, in
    /// ascending order. Contracts with no `expiration` are kept and returned by
    /// [`calls`](Self::calls) and [`puts`](Self::puts), but belong to no listed
    /// expiration. Strikes are the sorted, de-duplicated union over all contracts.
    ///
    /// `provider_id` starts as `None`; set the field to name the serving provider.
    pub fn from_contracts(
        underlying_symbol: impl Into<String>,
        expiration_dates: Vec<i64>,
        calls: Vec<OptionContract>,
        puts: Vec<OptionContract>,
    ) -> Self {
        let mut by_expiration: BTreeMap<i64, (Vec<OptionContract>, Vec<OptionContract>)> =
            BTreeMap::new();
        for contract in calls {
            by_expiration
                .entry(contract.expiration.unwrap_or(0))
                .or_default()
                .0
                .push(contract);
        }
        for contract in puts {
            by_expiration
                .entry(contract.expiration.unwrap_or(0))
                .or_default()
                .1
                .push(contract);
        }

        let mut strikes: Vec<f64> = by_expiration
            .values()
            .flat_map(|(calls, puts)| calls.iter().chain(puts).map(|c| c.strike))
            .collect();
        strikes.sort_by(|a, b| a.total_cmp(b));
        strikes.dedup_by(|a, b| a.total_cmp(b).is_eq());

        let expiration_dates = if expiration_dates.is_empty() {
            by_expiration
                .keys()
                .copied()
                .filter(|&date| date != 0)
                .collect()
        } else {
            let mut dates = expiration_dates;
            dates.sort_unstable();
            dates.dedup();
            dates
        };

        let options = by_expiration
            .into_iter()
            .map(|(expiration_date, (calls, puts))| OptionChainData {
                expiration_date,
                has_mini_options: None,
                calls: Some(calls),
                puts: Some(puts),
            })
            .collect();

        Self {
            option_chain: OptionChainContainer {
                result: vec![OptionChainResult {
                    underlying_symbol: Some(underlying_symbol.into()),
                    expiration_dates: Some(expiration_dates),
                    strikes: Some(strikes),
                    has_mini_options: None,
                    quote: None,
                    options,
                }],
                error: None,
            },
            provider_id: None,
        }
    }

    /// Get the first result
    pub(crate) fn first_result(&self) -> Option<&OptionChainResult> {
        self.option_chain.result.first()
    }

    /// Get available expiration dates
    pub fn expiration_dates(&self) -> Vec<i64> {
        self.first_result()
            .and_then(|r| r.expiration_dates.clone())
            .unwrap_or_default()
    }

    /// Map of expiration timestamp → loaded contract count (calls + puts).
    ///
    /// Yahoo only populates chains for the requested expiration, so this
    /// typically covers a single date; absent expirations are omitted.
    pub(crate) fn contract_counts(&self) -> std::collections::HashMap<i64, usize> {
        self.first_result()
            .map(|r| {
                r.options
                    .iter()
                    .map(|chain| {
                        let calls = chain.calls.as_ref().map_or(0, Vec::len);
                        let puts = chain.puts.as_ref().map_or(0, Vec::len);
                        (chain.expiration_date, calls + puts)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get strike prices
    pub fn strikes(&self) -> Vec<f64> {
        self.first_result()
            .and_then(|r| r.strikes.clone())
            .unwrap_or_default()
    }

    /// Earliest expiration date (Unix timestamp) with a loaded chain.
    ///
    /// For a Yahoo chain fetched with `options(None)` this is the nearest
    /// expiration. Contracts without an expiration are grouped under `0` by
    /// providers that build chains from flat contract lists; that group is
    /// skipped. `None` when no dated chain is loaded.
    pub fn loaded_expiration(&self) -> Option<i64> {
        self.first_result()?
            .options
            .iter()
            .map(|chain| chain.expiration_date)
            .filter(|&date| date != 0)
            .min()
    }

    /// Borrowing iterator over call contracts across all loaded expirations.
    ///
    /// Same contracts as [`calls`](Self::calls) without cloning them.
    pub fn calls_iter(&self) -> impl Iterator<Item = &OptionContract> {
        self.contracts_iter(|chain| chain.calls.as_deref())
    }

    /// Borrowing iterator over put contracts across all loaded expirations.
    ///
    /// Same contracts as [`puts`](Self::puts) without cloning them.
    pub fn puts_iter(&self) -> impl Iterator<Item = &OptionContract> {
        self.contracts_iter(|chain| chain.puts.as_deref())
    }

    fn contracts_iter<'a>(
        &'a self,
        side: impl Fn(&'a OptionChainData) -> Option<&'a [OptionContract]> + 'a,
    ) -> impl Iterator<Item = &'a OptionContract> {
        self.first_result()
            .into_iter()
            .flat_map(|r| r.options.iter())
            .flat_map(move |chain| side(chain).unwrap_or_default())
    }

    /// Get the call contracts of every expiration in this response, flattened.
    ///
    /// With Yahoo, a response fetched with `ticker.options(None)` holds only the
    /// nearest expiration; other providers may load several.
    ///
    /// Returns a `Contracts` wrapper that supports `.to_dataframe()` when
    /// the `dataframe` feature is enabled.
    ///
    /// # Example
    /// ```ignore
    /// # use finance_query_base as finance_query;
    /// let options = ticker.options(None).await?;
    /// for call in &*options.calls() {
    ///     println!("{}: strike={}", call.contract_symbol, call.strike);
    /// }
    /// // With dataframe feature:
    /// let df = options.calls().to_dataframe()?;
    /// ```
    pub fn calls(&self) -> Contracts {
        let contracts = self
            .first_result()
            .map(|r| {
                r.options
                    .iter()
                    .flat_map(|chain| chain.calls.as_deref().unwrap_or_default().iter())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Contracts(contracts)
    }

    /// Get the put contracts of every expiration in this response, flattened.
    ///
    /// A response fetched with `ticker.options(None)` holds only the nearest
    /// expiration.
    ///
    /// Returns a `Contracts` wrapper that supports `.to_dataframe()` when
    /// the `dataframe` feature is enabled.
    ///
    /// # Example
    /// ```ignore
    /// # use finance_query_base as finance_query;
    /// let options = ticker.options(None).await?;
    /// for put in &*options.puts() {
    ///     println!("{}: strike={}", put.contract_symbol, put.strike);
    /// }
    /// // With dataframe feature:
    /// let df = options.puts().to_dataframe()?;
    /// ```
    pub fn puts(&self) -> Contracts {
        let contracts = self
            .first_result()
            .map(|r| {
                r.options
                    .iter()
                    .flat_map(|chain| chain.puts.as_deref().unwrap_or_default().iter())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Contracts(contracts)
    }
}

#[cfg(feature = "dataframe")]
impl Options {
    /// Converts all option contracts (calls and puts) to a polars DataFrame.
    ///
    /// Flattens the contracts of every expiration in this response into a single DataFrame
    /// with a leading `symbol` column holding the underlying symbol (null when the chain has
    /// none) and an additional
    /// `option_type` column ("call" or "put").
    ///
    /// For separate DataFrames, use `options.calls().to_dataframe()` or
    /// `options.puts().to_dataframe()`.
    pub fn to_dataframe(&self) -> ::polars::prelude::PolarsResult<::polars::prelude::DataFrame> {
        use crate::__dataframe::enum_column;
        use crate::streaming::OptionType;
        use ::polars::prelude::{NamedFrom, Series};

        let calls = self.calls();
        let puts = self.puts();

        let mut calls_df = calls.to_dataframe()?;
        let mut puts_df = puts.to_dataframe()?;

        // Add option_type column
        let call_types = enum_column(
            "option_type".into(),
            std::iter::repeat_n(Some(&OptionType::Call), calls.len()),
        )?;
        let put_types = enum_column(
            "option_type".into(),
            std::iter::repeat_n(Some(&OptionType::Put), puts.len()),
        )?;

        calls_df.with_column(call_types)?;
        puts_df.with_column(put_types)?;

        // Combine into single DataFrame
        let underlying = self
            .first_result()
            .and_then(|r| r.underlying_symbol.as_deref());
        let mut frame = calls_df.vstack(&puts_df)?;
        let symbol = Series::new("symbol".into(), vec![underlying; frame.height()]);
        frame.insert_column(0, symbol.into())?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        serde_json::from_value(serde_json::json!({
            "optionChain": {
                "result": [{
                    "expirationDates": [100, 200],
                    "options": [{
                        "expirationDate": 100,
                        "calls": [{ "contractSymbol": "C1", "strike": 10.0 }],
                        "puts": [
                            { "contractSymbol": "P1", "strike": 9.0 },
                            { "contractSymbol": "P2", "strike": 8.0 }
                        ]
                    }]
                }],
                "error": null
            }
        }))
        .unwrap()
    }

    #[test]
    fn iterators_borrow_the_same_contracts_as_the_cloning_accessors() {
        let options = options();
        let calls: Vec<_> = options.calls_iter().map(|c| &c.contract_symbol).collect();
        let puts: Vec<_> = options.puts_iter().map(|c| &c.contract_symbol).collect();
        assert_eq!(calls, ["C1"]);
        assert_eq!(puts, ["P1", "P2"]);
        assert_eq!(options.calls().len(), calls.len());
        assert_eq!(options.puts().len(), puts.len());
    }

    #[cfg(feature = "dataframe")]
    #[test]
    fn frame_leads_with_the_underlying_symbol() {
        let unnamed = options().to_dataframe().unwrap();
        assert_eq!(unnamed.column("symbol").unwrap().null_count(), 3);

        let mut options = options();
        options.option_chain.result[0].underlying_symbol = Some("AAPL".into());
        let df = options.to_dataframe().unwrap();
        let symbols: Vec<_> = df.column("symbol").unwrap().str().unwrap().iter().collect();
        assert_eq!(df.get_column_names()[0].as_str(), "symbol");
        assert_eq!(symbols, [Some("AAPL"); 3]);
    }

    #[test]
    fn loaded_expiration_is_the_first_chain() {
        assert_eq!(options().loaded_expiration(), Some(100));
    }

    #[test]
    fn loaded_expiration_skips_undated_contracts_from_flat_providers() {
        let contract =
            |symbol: &str, expiration: Option<i64>| -> crate::models::options::OptionContract {
                serde_json::from_value(serde_json::json!({
                    "contractSymbol": symbol,
                    "strike": 1.0,
                    "expiration": expiration,
                }))
                .unwrap()
            };
        let options = crate::providers::build_options(
            "X".into(),
            Provider::Yahoo,
            vec![],
            vec![
                contract("C0", None),
                contract("C2", Some(200)),
                contract("C1", Some(100)),
            ],
            vec![],
        );
        assert_eq!(options.loaded_expiration(), Some(100));
    }

    #[test]
    fn empty_result_has_no_contracts_or_expiration() {
        let options: Options = serde_json::from_value(
            serde_json::json!({"optionChain": {"result": [], "error": null}}),
        )
        .unwrap();
        assert_eq!(options.loaded_expiration(), None);
        assert_eq!(options.calls_iter().count(), 0);
    }

    fn dated(symbol: &str, strike: f64, expiration: Option<i64>) -> OptionContract {
        serde_json::from_value(serde_json::json!({
            "contractSymbol": symbol,
            "strike": strike,
            "expiration": expiration,
        }))
        .unwrap()
    }

    #[test]
    fn from_contracts_round_trips_through_the_accessors() {
        let options = Options::from_contracts(
            "AAPL",
            vec![300, 100, 200],
            vec![
                dated("C200", 10.0, Some(200)),
                dated("C100", 12.0, Some(100)),
            ],
            vec![
                dated("P100", 10.0, Some(100)),
                dated("P200", 8.0, Some(200)),
            ],
        );
        assert_eq!(options.expiration_dates(), [100, 200, 300]);
        assert_eq!(options.strikes(), [8.0, 10.0, 12.0]);
        assert_eq!(options.loaded_expiration(), Some(100));
        let calls: Vec<_> = options.calls_iter().map(|c| &c.contract_symbol).collect();
        let puts: Vec<_> = options.puts_iter().map(|c| &c.contract_symbol).collect();
        assert_eq!(calls, ["C100", "C200"]);
        assert_eq!(puts, ["P100", "P200"]);
        assert_eq!(options.provider_id, None);
        assert_eq!(
            options.first_result().unwrap().underlying_symbol.as_deref(),
            Some("AAPL")
        );
    }

    #[test]
    fn from_contracts_derives_dates_when_none_are_listed() {
        let options = Options::from_contracts(
            "X",
            vec![],
            vec![
                dated("C2", 1.0, Some(200)),
                dated("C1", 1.0, Some(100)),
                dated("C0", 1.0, None),
            ],
            vec![],
        );
        assert_eq!(options.expiration_dates(), [100, 200]);
        assert_eq!(options.calls().len(), 3);
        assert_eq!(options.strikes(), [1.0]);
    }

    #[test]
    fn from_contracts_keeps_undated_contracts_out_of_the_loaded_expiration() {
        let options = Options::from_contracts(
            "X",
            vec![100],
            vec![dated("C0", 1.0, None), dated("C1", 2.0, Some(100))],
            vec![],
        );
        assert_eq!(options.calls().len(), 2);
        assert_eq!(options.loaded_expiration(), Some(100));
        assert_eq!(options.expiration_dates(), [100]);
    }
}
