//! US options data endpoints: realtime and historical options chains.

use finance_query_base::Provider;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::providers::Operation;
use finance_query_base::support::common::dates::parse_date;

use super::build_client;
use super::models::*;

/// Helper to parse options contracts from the response.
fn parse_contracts(json: &serde_json::Value) -> Result<Vec<OptionContractDTO>> {
    let data = json.get("data").and_then(|v| v.as_array()).ok_or_else(|| {
        FinanceError::response_structure("data", "Missing data array in options response")
    })?;

    Ok(data
        .iter()
        .filter_map(|c| {
            Some(OptionContractDTO {
                contractid: c.get("contractID")?.as_str()?.to_string(),
                symbol: c.get("symbol")?.as_str()?.to_string(),
                expiration: c.get("expiration")?.as_str()?.to_string(),
                strike: c.get("strike")?.as_str()?.parse().ok()?,
                option_type: c.get("type")?.as_str()?.to_string(),
                last: c.get("last").and_then(|v| v.as_str()?.parse().ok()),
                mark: c.get("mark").and_then(|v| v.as_str()?.parse().ok()),
                bid: c.get("bid").and_then(|v| v.as_str()?.parse().ok()),
                bid_size: c.get("bid_size").and_then(|v| v.as_str()?.parse().ok()),
                ask: c.get("ask").and_then(|v| v.as_str()?.parse().ok()),
                ask_size: c.get("ask_size").and_then(|v| v.as_str()?.parse().ok()),
                volume: c.get("volume").and_then(|v| v.as_str()?.parse().ok()),
                open_interest: c
                    .get("open_interest")
                    .and_then(|v| v.as_str()?.parse().ok()),
                implied_volatility: c
                    .get("implied_volatility")
                    .and_then(|v| v.as_str()?.parse().ok()),
                delta: c.get("delta").and_then(|v| v.as_str()?.parse().ok()),
                gamma: c.get("gamma").and_then(|v| v.as_str()?.parse().ok()),
                theta: c.get("theta").and_then(|v| v.as_str()?.parse().ok()),
                vega: c.get("vega").and_then(|v| v.as_str()?.parse().ok()),
                rho: c.get("rho").and_then(|v| v.as_str()?.parse().ok()),
            })
        })
        .collect())
}

/// Fetch realtime US options chain for a symbol.
///
/// # Arguments
///
/// * `symbol` - Underlying ticker symbol (e.g., `"AAPL"`)
/// * `contract` - Optional specific contract ID to filter
pub async fn realtime_options(symbol: &str, contract: Option<&str>) -> Result<OptionsChainDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol)];
    if let Some(c) = contract {
        params.push(("contract", c));
    }
    let json = client.get("REALTIME_OPTIONS", &params).await?;
    let contracts = parse_contracts(&json)?;

    Ok(OptionsChainDTO {
        symbol: symbol.to_string(),
        contracts,
    })
}

/// Fetch historical options chain for a symbol on a specific date.
///
/// # Arguments
///
/// * `symbol` - Underlying ticker symbol (e.g., `"AAPL"`)
/// * `date` - Date in `YYYY-MM-DD` format (optional, defaults to latest)
pub async fn historical_options(symbol: &str, date: Option<&str>) -> Result<OptionsChainDTO> {
    let client = build_client()?;
    let mut params = vec![("symbol", symbol)];
    if let Some(d) = date {
        params.push(("date", d));
    }
    let json = client.get("HISTORICAL_OPTIONS", &params).await?;
    let contracts = parse_contracts(&json)?;

    Ok(OptionsChainDTO {
        symbol: symbol.to_string(),
        contracts,
    })
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch the canonical options chain of one expiration, the nearest unexpired
/// one when `expiration` is `None`.
///
/// `HISTORICAL_OPTIONS` without a date returns every contract of the latest
/// session; `REALTIME_OPTIONS` needs a premium plan. `expiration_dates` lists
/// the expirations in that session dated today (New York) or later, and the
/// response holds no contracts when all of them have passed. An expiration the
/// session does not list is `NotSupported`.
pub async fn fetch_options_response(
    symbol: &str,
    expiration: Option<chrono::NaiveDate>,
) -> Result<finance_query_base::models::options::Options> {
    let chain = historical_options(symbol, None).await?;
    let today = finance_query_base::support::calendar::new_york_date(chrono::Utc::now());
    chain_to_canonical(chain, expiration, today)
}

fn chain_to_canonical(
    chain: OptionsChainDTO,
    wanted: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> Result<finance_query_base::models::options::Options> {
    let mut listed: Vec<chrono::NaiveDate> = chain
        .contracts
        .iter()
        .filter_map(|contract| parse_date(&contract.expiration))
        .collect();
    listed.sort_unstable();
    listed.dedup();
    let upcoming: Vec<chrono::NaiveDate> = listed
        .iter()
        .copied()
        .filter(|date| *date >= today)
        .collect();

    let selected = match wanted {
        Some(date) if !listed.contains(&date) => {
            return Err(Operation::Options.not_supported(Provider::AlphaVantage));
        }
        Some(date) => Some(date),
        None => upcoming.first().copied(),
    };

    let mut calls = Vec::new();
    let mut puts = Vec::new();
    for contract in chain.contracts {
        let expiration = parse_date(&contract.expiration);
        if expiration != selected {
            continue;
        }

        let contract_data = init!(finance_query_base::models::options::OptionContract {
            contract_symbol: contract.contractid,
            strike: contract.strike,
            currency: None,
            last_price: contract.last,
            change: None,
            change_percent: None,
            volume: contract.volume,
            open_interest: contract.open_interest,
            bid: contract.bid,
            ask: contract.ask,
            expiration,
            last_trade_date: None,
            implied_volatility: contract.implied_volatility,
            in_the_money: None,
        });

        if contract.option_type == "call" {
            calls.push(contract_data);
        } else {
            puts.push(contract_data);
        }
    }

    Ok(finance_query_base::providers::build_options(
        chain.symbol,
        Provider::AlphaVantage,
        upcoming,
        calls,
        puts,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract(id: &str, expiration: &str, strike: &str, kind: &str) -> serde_json::Value {
        serde_json::json!({
            "contractID": id,
            "symbol": "IBM",
            "expiration": expiration,
            "strike": strike,
            "type": kind,
            "last": "156.59",
            "mark": "156.35",
            "bid": "155.05",
            "bid_size": "17",
            "ask": "157.65",
            "ask_size": "54",
            "volume": "224",
            "open_interest": "0",
            "date": "2026-12-14",
            "implied_volatility": "0.01488",
            "delta": "1.00000",
            "gamma": "0.00000",
            "theta": "-0.01304",
            "vega": "0.00000",
            "rho": "0.01260"
        })
    }

    async fn historical_mock(server: &mut mockito::Server) -> mockito::Mock {
        let body = serde_json::json!({
            "endpoint": "Historical Options",
            "message": "success",
            "data": [
                contract("IBM981218C00115000", "2098-12-18", "115.00", "call"),
                contract("IBM981218P00115000", "2098-12-18", "115.00", "put"),
                contract("IBM990115C00300000", "2099-01-15", "300.00", "call"),
            ]
        });
        server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "HISTORICAL_OPTIONS".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "IBM".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body.to_string())
            .expect(1)
            .create_async()
            .await
    }

    #[test]
    fn expirations_before_today_are_neither_defaulted_nor_listed() {
        let session = serde_json::json!({
            "data": [
                contract("IBM261224C00115000", "2026-12-24", "115.00", "call"),
                contract("IBM270115C00300000", "2027-01-15", "300.00", "call"),
            ]
        });
        let chain = OptionsChainDTO {
            symbol: "IBM".to_string(),
            contracts: parse_contracts(&session).unwrap(),
        };
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let later = chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap();

        let options = chain_to_canonical(chain, None, today).unwrap();

        assert_eq!(options.chains[0].expiration_date, Some(later));
        assert_eq!(options.expiration_dates(), [later]);
    }

    #[tokio::test]
    async fn an_expiration_narrows_the_latest_chain() {
        let mut server = mockito::Server::new_async().await;
        let mock = historical_mock(&mut server).await;
        let wanted = chrono::NaiveDate::from_ymd_opt(2099, 1, 15);

        let options =
            super::super::with_mock_server(&server.url(), fetch_options_response("IBM", wanted))
                .await
                .unwrap();

        let calls = options.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].contract_symbol, "IBM990115C00300000");
        assert!(options.puts().is_empty());
        assert_eq!(options.expiration_dates().len(), 2);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn no_expiration_returns_the_nearest_chain_and_every_date() {
        let mut server = mockito::Server::new_async().await;
        let mock = historical_mock(&mut server).await;

        let options =
            super::super::with_mock_server(&server.url(), fetch_options_response("IBM", None))
                .await
                .unwrap();

        assert_eq!(options.chains.len(), 1);
        assert_eq!(
            options.chains[0].expiration_date,
            chrono::NaiveDate::from_ymd_opt(2098, 12, 18)
        );
        assert_eq!(options.calls().len(), 1);
        assert_eq!(options.puts().len(), 1);
        assert_eq!(options.expiration_dates().len(), 2);
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn an_expiration_the_session_lacks_is_not_supported() {
        let mut server = mockito::Server::new_async().await;
        let mock = historical_mock(&mut server).await;
        let wanted = chrono::NaiveDate::from_ymd_opt(2099, 2, 19);

        let err =
            super::super::with_mock_server(&server.url(), fetch_options_response("IBM", wanted))
                .await
                .unwrap_err();

        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err}");
        mock.assert_async().await;
    }
}
