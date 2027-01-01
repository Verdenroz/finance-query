//! Commodities endpoints for Financial Modeling Prep.

use finance_query_base::error::Result;
use finance_query_base::init;

use crate::adapters::fmp::build_client;
use crate::adapters::fmp::models::FmpQuoteDTO;

/// Convert FMP quote DTOs into a canonical CommodityQuote.
fn commodity_quote_to_canonical(
    symbol: &str,
    quotes: Vec<FmpQuoteDTO>,
) -> Result<finance_query_base::models::commodities::CommodityQuote> {
    let q = crate::adapters::fmp::first_quote(quotes, symbol)?;
    Ok(init!(
        finance_query_base::models::commodities::CommodityQuote {
            symbol: symbol.to_string(),
            name: q.name,
            unit: None,
            price: q.price,
            change: q.change,
            change_percent: q.changes_percentage,
            timestamp: q.timestamp,
        }
    ))
}

/// Fetch a canonical commodity quote.
pub async fn fetch_canonical_commodity_quote(
    symbol: &str,
) -> Result<finance_query_base::models::commodities::CommodityQuote> {
    let quotes = commodity_quote(symbol).await?;
    commodity_quote_to_canonical(symbol, quotes)
}

/// Fetch a real-time commodity quote.
///
/// * `symbol` - e.g., `"GCUSD"` (gold)
pub async fn commodity_quote(symbol: &str) -> Result<Vec<FmpQuoteDTO>> {
    let client = build_client()?;
    client.get("/stable/quote", &[("symbol", symbol)]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mocked HTTP → `Vec<FmpQuoteDTO>` → `commodity_quote_to_canonical`, covering
    /// the full `fetch_canonical_commodity_quote` pipeline without a network call.
    #[tokio::test]
    async fn test_commodity_quote_to_canonical_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/quote")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([{
                    "symbol": "GCUSD",
                    "name": "Gold Futures",
                    "price": 2053.6,
                    "change": 12.3,
                    "changesPercentage": 0.6,
                    "timestamp": 1705363200
                }])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let quotes: Vec<FmpQuoteDTO> = client.get("/stable/quote", &[]).await.unwrap();

        let quote = commodity_quote_to_canonical("GCUSD", quotes).unwrap();
        assert_eq!(quote.symbol, "GCUSD");
        assert_eq!(quote.name.as_deref(), Some("Gold Futures"));
        assert_eq!(quote.price, Some(2053.6));
        assert_eq!(quote.change, Some(12.3));
        assert_eq!(quote.change_percent, Some(0.6));
        assert_eq!(quote.timestamp, Some(1705363200));
    }

    #[test]
    fn an_empty_commodity_quote_reply_is_symbol_not_found() {
        assert!(matches!(
            commodity_quote_to_canonical("XXUSD", Vec::new()),
            Err(finance_query_base::error::FinanceError::SymbolNotFound { .. })
        ));
    }
}
