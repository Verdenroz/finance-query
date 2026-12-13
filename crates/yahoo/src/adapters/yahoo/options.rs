/// Options endpoint
///
/// Fetches options chain data including calls, puts, strikes, and expirations.
use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::Provider;
use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::options::{OptionContract, Options};
use finance_query_base::providers::build_options;
use finance_query_base::support::common::dates::epoch_day_of;
use serde::Deserialize;

/// Fetch options chain and return a canonical `Options` model.
///
/// Delegates to [`YahooClient::get_options`] for the typed result.
pub async fn fetch(
    client: &YahooClient,
    symbol: &str,
    date: Option<i64>,
) -> Result<finance_query_base::models::options::Options> {
    client.get_options(symbol, date).await
}

#[derive(Deserialize)]
pub(super) struct OptionChainEnvelope {
    #[serde(rename = "optionChain", default)]
    option_chain: OptionChainContainer,
}

#[derive(Deserialize, Default)]
struct OptionChainContainer {
    #[serde(default)]
    result: Vec<OptionChainResult>,
}

#[derive(Deserialize)]
struct OptionChainResult {
    #[serde(rename = "expirationDates", default)]
    expiration_dates: Vec<i64>,
    #[serde(default)]
    options: Vec<OptionChainData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionChainData {
    expiration_date: Option<i64>,
    #[serde(default)]
    calls: Vec<ContractDto>,
    #[serde(default)]
    puts: Vec<ContractDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContractDto {
    #[serde(default)]
    contract_symbol: String,
    #[serde(default)]
    strike: f64,
    currency: Option<String>,
    last_price: Option<f64>,
    change: Option<f64>,
    percent_change: Option<f64>,
    volume: Option<f64>,
    open_interest: Option<f64>,
    bid: Option<f64>,
    ask: Option<f64>,
    contract_size: Option<String>,
    expiration: Option<i64>,
    last_trade_date: Option<i64>,
    implied_volatility: Option<f64>,
    in_the_money: Option<bool>,
}

impl ContractDto {
    fn into_contract(self, chain_expiration: Option<i64>) -> OptionContract {
        let c = self;
        init!(OptionContract {
            contract_symbol: c.contract_symbol,
            strike: c.strike,
            currency: c.currency,
            last_price: c.last_price,
            change: c.change,
            change_percent: c.percent_change,
            volume: c.volume,
            open_interest: c.open_interest,
            bid: c.bid,
            ask: c.ask,
            contract_size: c.contract_size,
            expiration: c.expiration.or(chain_expiration).and_then(epoch_day_of),
            last_trade_date: c.last_trade_date,
            implied_volatility: c.implied_volatility,
            in_the_money: c.in_the_money,
        })
    }
}

impl OptionChainEnvelope {
    pub(super) fn into_options(self, symbol: &str) -> Options {
        let Some(result) = self.option_chain.result.into_iter().next() else {
            return build_options(
                symbol.to_string(),
                Provider::Yahoo,
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
        };
        let (mut calls, mut puts) = (Vec::new(), Vec::new());
        for chain in result.options {
            let expiration = chain.expiration_date;
            calls.extend(chain.calls.into_iter().map(|c| c.into_contract(expiration)));
            puts.extend(chain.puts.into_iter().map(|c| c.into_contract(expiration)));
        }
        build_options(
            symbol.to_string(),
            Provider::Yahoo,
            result
                .expiration_dates
                .into_iter()
                .filter_map(epoch_day_of)
                .collect(),
            calls,
            puts,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;

    fn day(year: i32, month: u32, day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn envelope_converts_to_a_flat_options_model() {
        let envelope: OptionChainEnvelope = serde_json::from_value(serde_json::json!({
            "optionChain": {
                "result": [{
                    "underlyingSymbol": "AAPL",
                    "expirationDates": [1_735_776_000, 1_735_689_600],
                    "strikes": [10.0],
                    "hasMiniOptions": false,
                    "quote": {"symbol": "AAPL"},
                    "options": [{
                        "expirationDate": 1_735_689_600,
                        "hasMiniOptions": false,
                        "calls": [{
                            "contractSymbol": "C1",
                            "strike": 10.0,
                            "expiration": 1_735_689_600,
                            "inTheMoney": true
                        }],
                        "puts": [{"contractSymbol": "P1", "strike": 9.0}]
                    }]
                }],
                "error": null
            }
        }))
        .unwrap();
        let options = envelope.into_options("AAPL");
        let json = serde_json::to_value(&options).unwrap();
        assert!(json.get("optionChain").is_none());
        assert_eq!(options.underlying_symbol.as_deref(), Some("AAPL"));
        assert_eq!(options.expiration_dates, [day(2025, 1, 1), day(2025, 1, 2)]);
        assert_eq!(options.strikes, [9.0, 10.0]);
        assert_eq!(options.chains.len(), 1);
        assert_eq!(options.chains[0].expiration_date, Some(day(2025, 1, 1)));
        assert_eq!(options.calls()[0].in_the_money, Some(true));
        assert_eq!(options.puts()[0].expiration, Some(day(2025, 1, 1)));
        assert_eq!(options.provider_id, Some(Provider::Yahoo));
    }

    #[test]
    fn empty_result_converts_to_an_empty_chain() {
        let envelope: OptionChainEnvelope = serde_json::from_value(serde_json::json!({
            "optionChain": {"result": [], "error": null}
        }))
        .unwrap();
        let options = envelope.into_options("AAPL");
        assert!(options.chains.is_empty());
        assert!(options.expiration_dates.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_options() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let result = fetch(&client, "AAPL", None).await;
        assert!(result.is_ok());
    }
}
