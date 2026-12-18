use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::market::industries::IndustryData;

/// Fetch detailed industry data from Yahoo Finance
///
/// Returns comprehensive industry information including overview, performance,
/// top companies, top performing companies, top growth companies, and research reports.
///
/// # Arguments
///
/// * `client` - Yahoo Finance client
/// * `industry_key` - The industry key/slug (e.g., "semiconductors", "software-infrastructure")
///
/// Delegates to [`YahooClient::get_industry`] for the typed result.
pub async fn fetch(client: &YahooClient, industry_key: &str) -> Result<IndustryData> {
    client.get_industry(industry_key).await
}
