use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::market::hours::MarketHours;

/// Fetch market hours/time data
///
/// Returns market status for various markets.
///
/// # Arguments
///
/// * `client` - Yahoo Finance client
/// * `region` - Optional region override (e.g., "US", "JP", "GB"). If None, uses client's configured region.
///
/// Delegates to [`YahooClient::get_hours`] for the typed result.
pub async fn fetch(client: &YahooClient, region: Option<&str>) -> Result<MarketHours> {
    client.get_hours(region).await
}
