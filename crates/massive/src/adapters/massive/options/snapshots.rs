//! Options snapshot endpoints: options chain, single contract snapshot.

use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;
use serde::{Deserialize, Serialize};

use finance_query_base::Provider;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::options::OptionContract;
use finance_query_base::models::options::Options;
use finance_query_base::providers::build_options;
use finance_query_base::support::common::encode_path_segment;

use super::super::build_client;
use super::super::client::MassiveClient;
#[cfg(test)]
use super::super::models::PaginatedResponseDTO;

/// Greeks for an options contract snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsGreeksDTO {
    /// Delta: rate of change of the option price with respect to the underlying.
    pub delta: Option<f64>,
    /// Gamma: rate of change of delta with respect to the underlying.
    pub gamma: Option<f64>,
    /// Theta: rate of change of the option price with respect to time.
    pub theta: Option<f64>,
    /// Vega: rate of change of the option price with respect to volatility.
    pub vega: Option<f64>,
}

/// Contract details within an options snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsSnapshotDetailsDTO {
    /// Contract type: `"call"` or `"put"`.
    pub contract_type: Option<String>,
    /// Exercise style: `"american"` or `"european"`.
    pub exercise_style: Option<String>,
    /// Expiration date (`"YYYY-MM-DD"`).
    pub expiration_date: Option<String>,
    /// Number of shares per contract.
    pub shares_per_contract: Option<u32>,
    /// Strike price.
    pub strike_price: Option<f64>,
    /// Options ticker symbol.
    pub ticker: Option<String>,
}

/// Underlying asset data within an options snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsUnderlyingAssetDTO {
    /// Change in price since previous close.
    pub change_to_break_even: Option<f64>,
    /// Last updated timestamp (nanoseconds).
    pub last_updated: Option<i64>,
    /// Current price of the underlying.
    pub price: Option<f64>,
    /// Underlying ticker symbol.
    pub ticker: Option<String>,
    /// Timeframe of the underlying data.
    pub timeframe: Option<String>,
}

/// Last quote data within an options snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsSnapshotQuoteDTO {
    /// Ask price.
    pub ask: Option<f64>,
    /// Ask size.
    pub ask_size: Option<f64>,
    /// Bid price.
    pub bid: Option<f64>,
    /// Bid size.
    pub bid_size: Option<f64>,
    /// Last updated timestamp (nanoseconds).
    pub last_updated: Option<i64>,
    /// Midpoint price.
    pub midpoint: Option<f64>,
    /// Timeframe of the quote data.
    pub timeframe: Option<String>,
}

/// Last trade data within an options snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsSnapshotTradeDTO {
    /// Conditions.
    pub conditions: Option<Vec<i32>>,
    /// Exchange ID.
    pub exchange: Option<i32>,
    /// TradeDTO price.
    pub price: Option<f64>,
    /// SIP timestamp (nanoseconds).
    pub sip_timestamp: Option<i64>,
    /// TradeDTO size.
    pub size: Option<f64>,
    /// Timeframe of the trade data.
    pub timeframe: Option<String>,
}

/// The session aggregate inside an options snapshot. Unlike the stock
/// snapshot's single-letter bar keys, options snapshots spell the fields out.
/// A contract that hasn't traded yet in the session carries only `volume` and
/// `previous_close`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsSnapshotDayDTO {
    /// Change from the previous close.
    pub change: Option<f64>,
    /// Percent change from the previous close.
    pub change_percent: Option<f64>,
    /// Session close (latest price while the session is open).
    pub close: Option<f64>,
    /// Session high.
    pub high: Option<f64>,
    /// When the aggregate last changed (nanoseconds).
    pub last_updated: Option<i64>,
    /// Session low.
    pub low: Option<f64>,
    /// Session open.
    pub open: Option<f64>,
    /// Previous session's close.
    pub previous_close: Option<f64>,
    /// Session volume.
    pub volume: Option<f64>,
    /// Session volume-weighted average price.
    pub vwap: Option<f64>,
}

/// A single options contract snapshot from the chain or individual lookup.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OptionsSnapshotDTO {
    /// Break-even price for the contract.
    pub break_even_price: Option<f64>,
    /// Current session's aggregate for the contract.
    pub day: Option<OptionsSnapshotDayDTO>,
    /// Contract details (strike, expiration, type).
    pub details: Option<OptionsSnapshotDetailsDTO>,
    /// Option greeks (delta, gamma, theta, vega).
    pub greeks: Option<OptionsGreeksDTO>,
    /// Implied volatility.
    pub implied_volatility: Option<f64>,
    /// Last quote for this contract.
    pub last_quote: Option<OptionsSnapshotQuoteDTO>,
    /// Last trade for this contract.
    pub last_trade: Option<OptionsSnapshotTradeDTO>,
    /// Open interest.
    pub open_interest: Option<u64>,
    /// Underlying asset data.
    pub underlying_asset: Option<OptionsUnderlyingAssetDTO>,
}

/// Fetch the options chain snapshot for an underlying ticker.
///
/// Returns a paginated list of options contract snapshots.
///
/// # Arguments
///
/// * `underlying` - Underlying stock ticker (e.g., `"AAPL"`)
/// * `params` - Query params such as `strike_price`, `expiration_date`,
///   `contract_type`, `order`, `limit`, `sort`
#[cfg(test)]
pub(crate) async fn options_chain_snapshot(
    underlying: &str,
    params: &[(&str, &str)],
) -> Result<PaginatedResponseDTO<OptionsSnapshotDTO>> {
    let client = build_client()?;
    let path = format!("/v3/snapshot/options/{}", encode_path_segment(underlying));
    client.get(&path, params).await
}

/// Map a single options snapshot DTO to a canonical OptionContract, or `None`
/// when it names no contract or strike.
fn map_snapshot_to_contract(s: &OptionsSnapshotDTO) -> Option<OptionContract> {
    let details = s.details.as_ref();
    let day = s.day.as_ref();
    let last_trade = s.last_trade.as_ref();
    let last_quote = s.last_quote.as_ref();
    Some(init!(OptionContract {
        contract_symbol: details
            .and_then(|d| d.ticker.as_deref())
            .map(|t| t.strip_prefix("O:").unwrap_or(t).to_string())?,
        strike: details.and_then(|d| d.strike_price)?,
        currency: None,
        last_price: last_trade
            .and_then(|t| t.price)
            .or_else(|| day.and_then(|d| d.close)),
        change: day.and_then(|d| d.change),
        change_percent: day.and_then(|d| d.change_percent),
        volume: day.and_then(|d| d.volume),
        open_interest: s.open_interest.map(|v| v as f64),
        bid: last_quote.and_then(|q| q.bid),
        ask: last_quote.and_then(|q| q.ask),
        expiration: details
            .as_ref()
            .and_then(|d| d.expiration_date.as_deref())
            .and_then(parse_date),
        last_trade_date: None,
        implied_volatility: s.implied_volatility,
        in_the_money: None,
    }))
}

/// Most contracts Massive returns per chain page.
const CHAIN_PAGE_SIZE: &str = "250";

/// Most chain pages one call follows, 10,000 contracts. A chain that needs
/// more is an error rather than a silently cut list.
const MAX_CHAIN_PAGES: usize = 40;

/// Every contract snapshot in a chain, following `next_url` page by page.
async fn chain_snapshots(
    client: &MassiveClient,
    symbol: &str,
    params: &[(&str, &str)],
) -> Result<Vec<OptionsSnapshotDTO>> {
    let path = format!("/v3/snapshot/options/{}", encode_path_segment(symbol));
    client.all_pages(&path, params, MAX_CHAIN_PAGES).await
}

/// Every contract snapshot of an underlying's chain.
pub(crate) async fn full_chain_snapshots(underlying: &str) -> Result<Vec<OptionsSnapshotDTO>> {
    chain_snapshots(&build_client()?, underlying, &[("limit", CHAIN_PAGE_SIZE)]).await
}

#[cfg(test)]
pub(crate) async fn full_chain_snapshots_at(
    base_url: &str,
    underlying: &str,
) -> Result<Vec<OptionsSnapshotDTO>> {
    let client = super::super::build_test_client(base_url)?;
    chain_snapshots(&client, underlying, &[("limit", CHAIN_PAGE_SIZE)]).await
}

/// Fetch options chain (canonical) for a stock ticker.
///
/// Follows every page of the chain, 250 contracts per request, so
/// `expiration_dates` lists every expiration and no contract is dropped. A
/// chain longer than 10,000 contracts is an error. A `date` no contract
/// expires on is a not-found error, so dispatch falls through to the next provider.
pub async fn fetch_options_response(
    symbol: &str,
    date: Option<chrono::NaiveDate>,
) -> Result<Options> {
    options_at(&build_client()?, symbol, date).await
}

async fn options_at(
    client: &MassiveClient,
    symbol: &str,
    date: Option<chrono::NaiveDate>,
) -> Result<Options> {
    let date_str_opt = date.map(|date| date.to_string());
    let mut params: Vec<(&str, &str)> = vec![("limit", CHAIN_PAGE_SIZE)];
    if let Some(ref ds) = date_str_opt {
        params.push(("expiration_date", ds.as_str()));
    }

    let snapshots = chain_snapshots(client, symbol, &params).await?;
    if let Some(date) = date.filter(|_| snapshots.is_empty()) {
        return Err(FinanceError::symbol_not_found(
            symbol,
            format!("Massive lists no contracts expiring on {date}"),
        ));
    }

    // Collect unique expiration dates (sorted).
    let expiration_dates: Vec<chrono::NaiveDate> = snapshots
        .iter()
        .filter_map(|s| {
            s.details
                .as_ref()
                .and_then(|d| d.expiration_date.as_deref())
                .and_then(parse_date)
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    let calls: Vec<OptionContract> = snapshots
        .iter()
        .filter(|s| s.details.as_ref().and_then(|d| d.contract_type.as_deref()) == Some("call"))
        .filter_map(map_snapshot_to_contract)
        .collect();

    let puts: Vec<OptionContract> = snapshots
        .iter()
        .filter(|s| s.details.as_ref().and_then(|d| d.contract_type.as_deref()) == Some("put"))
        .filter_map(map_snapshot_to_contract)
        .collect();

    Ok(build_options(
        symbol.to_string(),
        Provider::Massive,
        expiration_dates,
        calls,
        puts,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_without_a_contract_or_strike_are_dropped() {
        let snapshots: Vec<OptionsSnapshotDTO> = serde_json::from_value(serde_json::json!([
            { "details": { "contract_type": "call", "expiration_date": "2025-01-17", "strike_price": 150.0, "ticker": "O:AAPL250117C00150000" } },
            { "details": { "contract_type": "call", "expiration_date": "2025-01-17", "ticker": "O:AAPL250117C00155000" } },
            { "details": { "contract_type": "call", "expiration_date": "2025-01-17", "strike_price": 160.0 } }
        ]))
        .unwrap();
        let contracts: Vec<_> = snapshots
            .iter()
            .filter_map(map_snapshot_to_contract)
            .collect();
        assert_eq!(contracts.len(), 1);
        assert_eq!(contracts[0].contract_symbol, "AAPL250117C00150000");
        assert_eq!(contracts[0].strike, 150.0);
    }

    #[test]
    fn contract_expiration_is_the_detail_date() {
        let snapshot: OptionsSnapshotDTO = serde_json::from_value(serde_json::json!({
            "details": {
                "expiration_date": "2026-01-15",
                "strike_price": 150.0,
                "ticker": "O:AAPL260115C00150000"
            }
        }))
        .unwrap();
        assert_eq!(
            map_snapshot_to_contract(&snapshot).unwrap().expiration,
            chrono::NaiveDate::from_ymd_opt(2026, 1, 15)
        );
    }

    #[tokio::test]
    async fn a_date_with_no_contracts_falls_through() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/v3/snapshot/options/AAPL")
            .match_query(mockito::Matcher::UrlEncoded(
                "expiration_date".into(),
                "2025-01-18".into(),
            ))
            .with_body(r#"{"status": "OK", "results": []}"#)
            .create_async()
            .await;
        let client = super::super::super::build_test_client(&server.url()).unwrap();

        let err = options_at(
            &client,
            "AAPL",
            chrono::NaiveDate::from_ymd_opt(2025, 1, 18),
        )
        .await
        .unwrap_err();

        assert!(err.is_not_found(), "{err}");
    }

    #[tokio::test]
    async fn test_options_chain_snapshot_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v3/snapshot/options/AAPL")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apiKey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "request_id": "abc123",
                    "status": "OK",
                    "results": [
                        {
                            "break_even_price": 155.30,
                            "day": {
                                "change": 0.25, "change_percent": 4.95, "close": 5.30,
                                "high": 5.50, "last_updated": 1705363200000000000_i64,
                                "low": 4.90, "open": 5.10, "previous_close": 5.05,
                                "volume": 1200.0, "vwap": 5.21
                            },
                            "details": {
                                "contract_type": "call",
                                "exercise_style": "american",
                                "expiration_date": "2025-01-17",
                                "shares_per_contract": 100,
                                "strike_price": 150.0,
                                "ticker": "O:AAPL250117C00150000"
                            },
                            "greeks": {
                                "delta": 0.65,
                                "gamma": 0.03,
                                "theta": -0.05,
                                "vega": 0.25
                            },
                            "implied_volatility": 0.32,
                            "last_quote": {
                                "ask": 5.40,
                                "ask_size": 10.0,
                                "bid": 5.20,
                                "bid_size": 15.0,
                                "last_updated": 1705363200000000000_i64,
                                "midpoint": 5.30
                            },
                            "last_trade": {
                                "price": 5.30,
                                "size": 5.0,
                                "exchange": 4,
                                "sip_timestamp": 1705363200000000000_i64
                            },
                            "open_interest": 25000,
                            "underlying_asset": {
                                "change_to_break_even": 5.30,
                                "last_updated": 1705363200000000000_i64,
                                "price": 150.00,
                                "ticker": "AAPL",
                                "timeframe": "2024-01-15"
                            }
                        }
                    ],
                    "resultsCount": 1
                })
                .to_string(),
            )
            .create_async()
            .await;

        let client = super::super::super::build_test_client(&server.url()).unwrap();
        let resp: PaginatedResponseDTO<OptionsSnapshotDTO> =
            client.get("/v3/snapshot/options/AAPL", &[]).await.unwrap();

        let results = resp.results.unwrap();
        assert_eq!(results.len(), 1);
        assert!((results[0].break_even_price.unwrap() - 155.30).abs() < 0.01);
        assert!((results[0].implied_volatility.unwrap() - 0.32).abs() < 0.01);

        let greeks = results[0].greeks.as_ref().unwrap();
        assert!((greeks.delta.unwrap() - 0.65).abs() < 0.01);
        assert!((greeks.theta.unwrap() - (-0.05)).abs() < 0.01);

        let details = results[0].details.as_ref().unwrap();
        assert_eq!(details.contract_type.as_deref(), Some("call"));
        assert!((details.strike_price.unwrap() - 150.0).abs() < 0.01);

        assert_eq!(results[0].open_interest, Some(25000));

        let contract = map_snapshot_to_contract(&results[0]).unwrap();
        assert_eq!(contract.volume, Some(1200.0));
        assert_eq!(contract.change, Some(0.25));
        assert_eq!(contract.change_percent, Some(4.95));
    }

    fn chain_page(ticker: &str, next_url: Option<String>) -> String {
        serde_json::json!({
            "status": "OK",
            "results": [{ "details": {
                "contract_type": "put",
                "expiration_date": "2025-01-17",
                "strike_price": 150.0,
                "ticker": ticker
            } }],
            "next_url": next_url
        })
        .to_string()
    }

    #[tokio::test]
    async fn the_chain_follows_every_page() {
        let mut server = mockito::Server::new_async().await;
        let path = "/v3/snapshot/options/AAPL";
        let second = server
            .mock("GET", path)
            .match_query(mockito::Matcher::UrlEncoded("cursor".into(), "p2".into()))
            .with_body(chain_page("O:AAPL250117P00150000", None))
            .create_async()
            .await;
        let first = server
            .mock("GET", path)
            .match_query(mockito::Matcher::Any)
            .with_body(chain_page(
                "O:AAPL250117C00150000",
                Some(format!("{}{path}?cursor=p2", server.url())),
            ))
            .create_async()
            .await;

        let client = super::super::super::build_test_client(&server.url()).unwrap();
        let snapshots = chain_snapshots(&client, "AAPL", &[]).await.unwrap();

        first.assert_async().await;
        second.assert_async().await;
        let tickers: Vec<_> = snapshots
            .iter()
            .filter_map(|s| s.details.as_ref()?.ticker.as_deref())
            .collect();
        assert_eq!(tickers, ["O:AAPL250117C00150000", "O:AAPL250117P00150000"]);
    }
}
