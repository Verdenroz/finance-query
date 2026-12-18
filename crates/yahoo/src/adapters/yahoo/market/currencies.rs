/// Currencies endpoint
///
/// Fetch available currencies from Yahoo Finance.
use crate::adapters::yahoo::client::YahooClient;
use finance_query_base::error::Result;
use finance_query_base::models::market::currencies::Currency;

/// Fetch currencies from Yahoo Finance.
///
/// Delegates to [`YahooClient::get_currencies`] for the typed result.
pub async fn fetch(client: &YahooClient) -> Result<Vec<Currency>> {
    client.get_currencies().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::config::ClientConfig;

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_fetch_currencies() {
        let client = YahooClient::new(ClientConfig::default()).await.unwrap();
        let result = fetch(&client).await;
        assert!(result.is_ok());
    }
}
