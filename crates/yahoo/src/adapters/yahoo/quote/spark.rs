//! Spark endpoint for batch sparkline data.
//!
//! Fetches lightweight chart data for multiple symbols in a single request.
//! Optimized for sparkline rendering with only close prices by default.

use crate::adapters::yahoo::client::YahooClient;
use crate::adapters::yahoo::endpoints::api;
use finance_query_base::error::Result;
use finance_query_types::constants::{Interval, TimeRange};
use tracing::info;

/// Most symbols Yahoo accepts in one spark request; more get HTTP 400.
pub const MAX_SYMBOLS: usize = 20;

/// Spark requests in flight at once for one call; Yahoo answers bursts with 429s.
pub const MAX_CONCURRENT_REQUESTS: usize = 4;

/// Fetch spark data for up to [`MAX_SYMBOLS`] symbols in a single request.
///
/// This endpoint is optimized for sparkline charts, returning only close prices
/// by default. It's more efficient than multiple chart requests when you need
/// simple price trends for many symbols.
///
/// # Arguments
///
/// * `client` - The Yahoo Finance client
/// * `symbols` - Slice of stock symbols (e.g., `["AAPL", "MSFT", "GOOGL"]`)
/// * `interval` - Time interval between data points
/// * `range` - Time range to fetch data for
pub async fn fetch(
    client: &YahooClient,
    symbols: &[&str],
    interval: Interval,
    range: TimeRange,
) -> Result<serde_json::Value> {
    if symbols.is_empty() {
        return Err(finance_query_base::error::FinanceError::invalid_parameter(
            "symbols",
            "At least one symbol is required",
        ));
    }

    let symbols_joined = symbols
        .iter()
        .map(|symbol| crate::adapters::yahoo::common::validate_symbol(symbol))
        .collect::<finance_query_base::error::Result<Vec<_>>>()?
        .join(",");
    info!(target: log_target!(),
        "Fetching spark for {} symbols ({}, {})",
        symbols.len(),
        interval.as_str(),
        range.as_str()
    );

    let url = api::SPARK;
    let params = [
        ("symbols", symbols_joined.as_str()),
        ("interval", interval.as_str()),
        ("range", range.as_str()),
        ("indicators", "close"),
        ("includeTimestamps", "true"),
        ("includePrePost", "false"),
    ];
    let response = client.request_with_params(url, &params).await?;

    YahooClient::json(response).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_spark() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let result = fetch(
            &client,
            &["AAPL", "MSFT"],
            Interval::FiveMinutes,
            TimeRange::OneDay,
        )
        .await;
        assert!(result.is_ok());
        let json = result.unwrap();
        assert!(json.get("spark").is_some());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_empty_symbols() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let result = fetch(&client, &[], Interval::FiveMinutes, TimeRange::OneDay).await;
        assert!(result.is_err());
    }
}
