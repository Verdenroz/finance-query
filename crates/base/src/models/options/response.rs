use super::chain::OptionChain;
use super::contract::{Contracts, OptionContract};
use crate::Provider;
use chrono::NaiveDate;
use finance_query_derive::Init;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An options chain for one underlying.
///
/// With Yahoo, `Ticker::options(None)` returns the chain for the nearest
/// expiration only; [`expiration_dates`](Self::expiration_dates) lists the
/// others to pass as `Some(date)`. Other providers may load several
/// expirations at once.
///
/// Use `Ticker::options()` to obtain options data; custom providers build it with
/// [`Options::from_contracts`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, Init)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Options {
    /// Underlying symbol
    pub underlying_symbol: Option<String>,

    /// Every listed expiration, including ones with no chain loaded
    #[serde(deserialize_with = "crate::kit::common::dates::iso_date_vec")]
    pub expiration_dates: Vec<NaiveDate>,

    /// Listed strike prices
    pub strikes: Vec<f64>,

    /// One chain per loaded expiration
    pub chains: Vec<OptionChain>,

    /// Which data provider served this data (e.g., "yahoo", "massive").
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider_id: Option<Provider>,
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
        expiration_dates: Vec<NaiveDate>,
        calls: Vec<OptionContract>,
        puts: Vec<OptionContract>,
    ) -> Self {
        let mut by_expiration: BTreeMap<
            Option<NaiveDate>,
            (Vec<OptionContract>, Vec<OptionContract>),
        > = BTreeMap::new();
        for contract in calls {
            by_expiration
                .entry(contract.expiration)
                .or_default()
                .0
                .push(contract);
        }
        for contract in puts {
            by_expiration
                .entry(contract.expiration)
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
            by_expiration.keys().copied().flatten().collect()
        } else {
            let mut dates = expiration_dates;
            dates.sort_unstable();
            dates.dedup();
            dates
        };

        let chains = by_expiration
            .into_iter()
            .map(|(expiration_date, (calls, puts))| OptionChain {
                expiration_date,
                calls,
                puts,
            })
            .collect();

        Self {
            underlying_symbol: Some(underlying_symbol.into()),
            expiration_dates,
            strikes,
            chains,
            provider_id: None,
        }
    }

    /// Get available expiration dates
    pub fn expiration_dates(&self) -> Vec<NaiveDate> {
        self.expiration_dates.clone()
    }

    /// Map of expiration date → loaded contract count (calls + puts).
    ///
    /// Yahoo only populates chains for the requested expiration, so this
    /// typically covers a single date; absent expirations are omitted.
    pub(crate) fn contract_counts(&self) -> std::collections::HashMap<NaiveDate, usize> {
        self.chains
            .iter()
            .filter_map(|chain| {
                Some((chain.expiration_date?, chain.calls.len() + chain.puts.len()))
            })
            .collect()
    }

    /// Get strike prices
    pub fn strikes(&self) -> Vec<f64> {
        self.strikes.clone()
    }

    /// Earliest expiration date with a loaded chain.
    ///
    /// For a Yahoo chain fetched with `options(None)` this is the nearest
    /// expiration. Contracts without an expiration are grouped under a `None` expiration by
    /// providers that build chains from flat contract lists; that group is
    /// skipped. `None` when no dated chain is loaded.
    pub fn loaded_expiration(&self) -> Option<NaiveDate> {
        self.chains
            .iter()
            .filter_map(|chain| chain.expiration_date)
            .min()
    }

    /// Borrowing iterator over call contracts across all loaded expirations.
    ///
    /// Same contracts as [`calls`](Self::calls) without cloning them.
    pub fn calls_iter(&self) -> impl Iterator<Item = &OptionContract> {
        self.contracts_iter(|chain| &chain.calls)
    }

    /// Borrowing iterator over put contracts across all loaded expirations.
    ///
    /// Same contracts as [`puts`](Self::puts) without cloning them.
    pub fn puts_iter(&self) -> impl Iterator<Item = &OptionContract> {
        self.contracts_iter(|chain| &chain.puts)
    }

    fn contracts_iter<'a>(
        &'a self,
        side: impl Fn(&'a OptionChain) -> &'a [OptionContract] + 'a,
    ) -> impl Iterator<Item = &'a OptionContract> {
        self.chains.iter().flat_map(side)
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
        Contracts(self.calls_iter().cloned().collect())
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
        Contracts(self.puts_iter().cloned().collect())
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
        use crate::OptionType;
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
        let underlying = self.underlying_symbol.as_deref();
        let mut frame = calls_df.vstack(&puts_df)?;
        let symbol = Series::new("symbol".into(), vec![underlying; frame.height()]);
        frame.insert_column(0, symbol.into())?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_provider_names_only_the_fields_it_fills() {
        let options = crate::init!(Options {
            underlying_symbol: Some("AAPL".to_string()),
            ..Default::default()
        });
        assert_eq!(options.underlying_symbol.as_deref(), Some("AAPL"));
        assert!(options.chains.is_empty() && options.provider_id.is_none());
    }

    fn day(seconds: i64) -> NaiveDate {
        crate::kit::common::dates::epoch_day_of(seconds).unwrap()
    }

    fn options() -> Options {
        serde_json::from_value(serde_json::json!({
            "underlyingSymbol": null,
            "expirationDates": ["2025-01-01", "2025-01-02"],
            "strikes": [],
            "chains": [{
                "expirationDate": "2025-01-01",
                "calls": [{ "contractSymbol": "C1", "strike": 10.0 }],
                "puts": [
                    { "contractSymbol": "P1", "strike": 9.0 },
                    { "contractSymbol": "P2", "strike": 8.0 }
                ]
            }]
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
        options.underlying_symbol = Some("AAPL".into());
        let df = options.to_dataframe().unwrap();
        let symbols: Vec<_> = df.column("symbol").unwrap().str().unwrap().iter().collect();
        assert_eq!(df.get_column_names()[0].as_str(), "symbol");
        assert_eq!(symbols, [Some("AAPL"); 3]);
    }

    #[test]
    fn loaded_expiration_is_the_first_chain() {
        assert_eq!(options().loaded_expiration(), Some(day(1_735_689_600)));
    }

    #[test]
    fn loaded_expiration_skips_undated_contracts_from_flat_providers() {
        let contract =
            |symbol: &str, expiration: Option<i64>| -> crate::models::options::OptionContract {
                serde_json::from_value(serde_json::json!({
                    "contractSymbol": symbol,
                    "strike": 1.0,
                    "expiration": expiration.map(day),
                }))
                .unwrap()
            };
        let options = crate::providers::build_options(
            "X".into(),
            Provider::Yahoo,
            vec![],
            vec![
                contract("C0", None),
                contract("C2", Some(1_735_776_000)),
                contract("C1", Some(1_735_689_600)),
            ],
            vec![],
        );
        assert_eq!(options.loaded_expiration(), Some(day(1_735_689_600)));
    }

    #[test]
    fn empty_result_has_no_contracts_or_expiration() {
        let options: Options = serde_json::from_value(serde_json::json!({
            "underlyingSymbol": null,
            "expirationDates": [],
            "strikes": [],
            "chains": []
        }))
        .unwrap();
        assert_eq!(options.loaded_expiration(), None);
        assert_eq!(options.calls_iter().count(), 0);
    }

    fn dated(symbol: &str, strike: f64, expiration: Option<i64>) -> OptionContract {
        serde_json::from_value(serde_json::json!({
            "contractSymbol": symbol,
            "strike": strike,
            "expiration": expiration.map(day),
        }))
        .unwrap()
    }

    #[test]
    fn from_contracts_round_trips_through_the_accessors() {
        let options = Options::from_contracts(
            "AAPL",
            vec![day(1_735_862_400), day(1_735_689_600), day(1_735_776_000)],
            vec![
                dated("C200", 10.0, Some(1_735_776_000)),
                dated("C100", 12.0, Some(1_735_689_600)),
            ],
            vec![
                dated("P100", 10.0, Some(1_735_689_600)),
                dated("P200", 8.0, Some(1_735_776_000)),
            ],
        );
        assert_eq!(
            options.expiration_dates(),
            [day(1_735_689_600), day(1_735_776_000), day(1_735_862_400)]
        );
        assert_eq!(options.strikes(), [8.0, 10.0, 12.0]);
        assert_eq!(options.loaded_expiration(), Some(day(1_735_689_600)));
        let calls: Vec<_> = options.calls_iter().map(|c| &c.contract_symbol).collect();
        let puts: Vec<_> = options.puts_iter().map(|c| &c.contract_symbol).collect();
        assert_eq!(calls, ["C100", "C200"]);
        assert_eq!(puts, ["P100", "P200"]);
        assert_eq!(options.provider_id, None);
        assert_eq!(options.underlying_symbol.as_deref(), Some("AAPL"));
    }

    #[test]
    fn from_contracts_derives_dates_when_none_are_listed() {
        let options = Options::from_contracts(
            "X",
            vec![],
            vec![
                dated("C2", 1.0, Some(1_735_776_000)),
                dated("C1", 1.0, Some(1_735_689_600)),
                dated("C0", 1.0, None),
            ],
            vec![],
        );
        assert_eq!(
            options.expiration_dates(),
            [day(1_735_689_600), day(1_735_776_000)]
        );
        assert_eq!(options.calls().len(), 3);
        assert_eq!(options.strikes(), [1.0]);
    }

    #[test]
    fn from_contracts_keeps_undated_contracts_out_of_the_loaded_expiration() {
        let options = Options::from_contracts(
            "X",
            vec![day(1_735_689_600)],
            vec![
                dated("C0", 1.0, None),
                dated("C1", 2.0, Some(1_735_689_600)),
            ],
            vec![],
        );
        assert_eq!(options.calls().len(), 2);
        assert_eq!(options.loaded_expiration(), Some(day(1_735_689_600)));
        assert_eq!(options.expiration_dates(), [day(1_735_689_600)]);
    }

    #[test]
    fn serialized_shape_is_flat_and_round_trips() {
        let options = Options::from_contracts(
            "AAPL",
            vec![day(1_735_689_600)],
            vec![dated("C100", 10.0, Some(1_735_689_600))],
            vec![dated("P100", 10.0, Some(1_735_689_600))],
        );
        let json = serde_json::to_value(&options).unwrap();
        assert!(json.get("optionChain").is_none());
        assert_eq!(json["underlyingSymbol"], "AAPL");
        assert_eq!(json["expirationDates"], serde_json::json!(["2025-01-01"]));
        assert_eq!(json["chains"][0]["expirationDate"], "2025-01-01");
        assert_eq!(json["chains"][0]["calls"][0]["expiration"], "2025-01-01");
        let back: Options = serde_json::from_value(json).unwrap();
        assert_eq!(back.chains.len(), 1);
        assert_eq!(back.calls().len(), 1);
        assert_eq!(back.puts().len(), 1);
    }
}
