use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::market::sectors::SectorData;
use finance_query_types::constants::sectors::Sector;

/// Fetch detailed sector data from Yahoo Finance
///
/// Returns comprehensive sector information including overview, performance,
/// top companies, ETFs, mutual funds, industries, and research reports.
///
/// # Arguments
///
/// * `client` - Yahoo Finance client
/// * `sector_type` - The sector to fetch data for
///
/// Delegates to [`YahooClient::get_sector`] for the typed result.
pub async fn fetch(client: &YahooClient, sector_type: Sector) -> Result<SectorData> {
    client.get_sector(sector_type).await
}
