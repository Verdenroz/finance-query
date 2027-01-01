//! Index endpoints for Financial Modeling Prep.

use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;
use finance_query_base::support::common::numbers::parse_cik;
use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;

use crate::adapters::fmp::build_client;
use crate::adapters::fmp::models::FmpQuoteDTO;

/// Convert FMP quote DTOs into a canonical IndexQuote.
fn index_quote_to_canonical(
    symbol: &str,
    quotes: Vec<FmpQuoteDTO>,
) -> Result<finance_query_base::models::indices::IndexQuote> {
    let q = crate::adapters::fmp::first_quote(quotes, symbol)?;
    Ok(init!(finance_query_base::models::indices::IndexQuote {
        symbol: symbol.to_string(),
        name: q.name,
        price: q.price,
        change: q.change,
        change_percent: q.changes_percentage,
        timestamp: q.timestamp,
    }))
}

/// Fetch a canonical index quote.
pub async fn fetch_canonical_index_quote(
    symbol: &str,
) -> Result<finance_query_base::models::indices::IndexQuote> {
    let quotes = crate::adapters::fmp::quote::quote(symbol).await?;
    index_quote_to_canonical(symbol, quotes)
}

/// A constituent of a major index (S&P 500, Nasdaq, Dow Jones).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IndexConstituentDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Company name.
    pub name: Option<String>,
    /// Sector.
    pub sector: Option<String>,
    /// Sub-sector.
    #[serde(rename = "subSector")]
    pub sub_sector: Option<String>,
    /// Headquarters location.
    #[serde(rename = "headQuarter")]
    pub head_quarter: Option<String>,
    /// Date first added to the index.
    #[serde(rename = "dateFirstAdded")]
    pub date_first_added: Option<String>,
    /// CIK number.
    pub cik: Option<String>,
    /// Year the company was founded.
    pub founded: Option<String>,
}

/// A historical change in index constituency.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HistoricalConstituentDTO {
    /// Date of the change.
    pub date: Option<String>,
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Security that was added.
    #[serde(rename = "addedSecurity")]
    pub added_security: Option<String>,
    /// Ticker that was removed.
    #[serde(rename = "removedTicker")]
    pub removed_ticker: Option<String>,
    /// Security that was removed.
    #[serde(rename = "removedSecurity")]
    pub removed_security: Option<String>,
    /// Reason for the change.
    pub reason: Option<String>,
}

/// Fetch current S&P 500 constituents.
pub async fn sp500_constituents() -> Result<Vec<IndexConstituentDTO>> {
    let client = build_client()?;
    client.get("/stable/sp500-constituent", &[]).await
}

/// Fetch current Nasdaq constituents.
pub async fn nasdaq_constituents() -> Result<Vec<IndexConstituentDTO>> {
    let client = build_client()?;
    client.get("/stable/nasdaq-constituent", &[]).await
}

/// Fetch current Dow Jones constituents.
pub async fn dow_constituents() -> Result<Vec<IndexConstituentDTO>> {
    let client = build_client()?;
    client.get("/stable/dowjones-constituent", &[]).await
}

/// Fetch historical S&P 500 constituent changes.
pub async fn historical_sp500() -> Result<Vec<HistoricalConstituentDTO>> {
    let client = build_client()?;
    client
        .get("/stable/historical-sp500-constituent", &[])
        .await
}

/// Convert a constituent DTO into the canonical model; a row without a symbol
/// identifies nothing and is dropped.
fn constituent_to_canonical(
    c: IndexConstituentDTO,
) -> Option<finance_query_base::models::indices::IndexConstituent> {
    Some(init!(
        finance_query_base::models::indices::IndexConstituent {
            symbol: c.symbol.filter(|s| !s.trim().is_empty())?,
            name: c.name,
            sector: c.sector,
            sub_sector: c.sub_sector,
            headquarters: c.head_quarter,
            date_first_added: c.date_first_added.as_deref().and_then(parse_date),
            cik: c.cik.as_deref().and_then(parse_cik),
            founded: c.founded,
        }
    ))
}

/// Fetch canonical constituents for a major index.
pub async fn fetch_index_constituents_response(
    index: finance_query_base::models::indices::MajorIndex,
) -> Result<Vec<finance_query_base::models::indices::IndexConstituent>> {
    use finance_query_base::models::indices::MajorIndex;
    let dtos = match index {
        MajorIndex::Sp500 => sp500_constituents().await?,
        MajorIndex::Nasdaq100 => nasdaq_constituents().await?,
        MajorIndex::DowJones => dow_constituents().await?,
        _ => {
            return Err(finance_query_base::providers::Operation::IndexConstituents
                .not_supported(finance_query_base::Provider::Fmp));
        }
    };
    Ok(dtos
        .into_iter()
        .filter_map(constituent_to_canonical)
        .collect())
}

/// Fetch canonical historical constituent changes for a major index.
///
/// FMP publishes historical changes for the S&P 500 only.
pub async fn fetch_index_constituent_changes_response(
    index: finance_query_base::models::indices::MajorIndex,
) -> Result<Vec<finance_query_base::models::indices::IndexConstituentChange>> {
    use finance_query_base::models::indices::MajorIndex;
    let dtos = match index {
        MajorIndex::Sp500 => historical_sp500().await?,
        _ => {
            return Err(
                finance_query_base::providers::Operation::IndexConstituentChanges
                    .not_supported(finance_query_base::Provider::Fmp),
            );
        }
    };
    Ok(dtos.into_iter().map(change_to_canonical).collect())
}

fn change_to_canonical(
    c: HistoricalConstituentDTO,
) -> finance_query_base::models::indices::IndexConstituentChange {
    // A removal-only row repeats the removed ticker in `symbol`.
    let added_security = c.added_security.filter(|s| !s.is_empty());
    init!(
        finance_query_base::models::indices::IndexConstituentChange {
            date: c.date.as_deref().and_then(parse_date),
            added_symbol: c.symbol.filter(|_| added_security.is_some()),
            added_security,
            removed_symbol: c.removed_ticker.filter(|s| !s.is_empty()),
            removed_security: c.removed_security.filter(|s| !s.is_empty()),
            reason: c.reason,
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn index_quote_carries_the_quote_timestamp() {
        let quotes: Vec<FmpQuoteDTO> = serde_json::from_value(serde_json::json!([{
            "symbol": "^GSPC",
            "name": "S&P 500",
            "price": 4783.83,
            "change": 14.0,
            "changePercentage": 0.29,
            "timestamp": 1705363200
        }]))
        .unwrap();

        let quote = index_quote_to_canonical("^GSPC", quotes).unwrap();
        assert_eq!(quote.name.as_deref(), Some("S&P 500"));
        assert_eq!(quote.timestamp, Some(1705363200));
    }

    #[test]
    fn a_removal_only_change_has_no_added_symbol() {
        let dto: HistoricalConstituentDTO = serde_json::from_value(serde_json::json!({
            "symbol": "SBNY",
            "addedSecurity": "",
            "removedTicker": "SBNY",
            "removedSecurity": "Signature Bank"
        }))
        .unwrap();
        let change = change_to_canonical(dto);
        assert_eq!(change.added_symbol, None);
        assert_eq!(change.added_security, None);
        assert_eq!(change.removed_symbol.as_deref(), Some("SBNY"));
        assert_eq!(change.removed_security.as_deref(), Some("Signature Bank"));
    }

    #[test]
    fn an_addition_keeps_its_symbol() {
        let dto: HistoricalConstituentDTO = serde_json::from_value(serde_json::json!({
            "symbol": "WDAY",
            "addedSecurity": "Workday, Inc.",
            "removedTicker": "AMTM",
            "removedSecurity": "Amentum Holdings, Inc."
        }))
        .unwrap();
        let change = change_to_canonical(dto);
        assert_eq!(change.added_symbol.as_deref(), Some("WDAY"));
        assert_eq!(change.removed_symbol.as_deref(), Some("AMTM"));
    }

    #[test]
    fn an_addition_only_change_has_no_removed_symbol() {
        let dto: HistoricalConstituentDTO = serde_json::from_value(serde_json::json!({
            "symbol": "WDAY",
            "addedSecurity": "Workday, Inc.",
            "removedTicker": "",
            "removedSecurity": ""
        }))
        .unwrap();
        let change = change_to_canonical(dto);
        assert_eq!(change.removed_symbol, None);
        assert_eq!(change.removed_security, None);
    }

    #[test]
    fn constituent_maps_all_fields() {
        let dto: IndexConstituentDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "name": "Apple Inc.",
            "sector": "Information Technology",
            "subSector": "Technology Hardware",
            "headQuarter": "Cupertino, CA",
            "dateFirstAdded": "1982-11-30",
            "cik": "0000320193",
            "founded": "1976"
        }))
        .unwrap();
        let c = constituent_to_canonical(dto).unwrap();
        assert_eq!(c.symbol, "AAPL");
        assert_eq!(c.sub_sector.as_deref(), Some("Technology Hardware"));
        assert_eq!(c.headquarters.as_deref(), Some("Cupertino, CA"));
        assert_eq!(c.date_first_added, NaiveDate::from_ymd_opt(1982, 11, 30));
        assert_eq!(c.cik, Some(320193));
        assert_eq!(c.founded.as_deref(), Some("1976"));
    }

    #[test]
    fn constituents_without_a_symbol_are_dropped() {
        for symbol in [serde_json::Value::Null, serde_json::json!("")] {
            let dto: IndexConstituentDTO =
                serde_json::from_value(serde_json::json!({"symbol": symbol, "name": "Gone"}))
                    .unwrap();
            assert!(constituent_to_canonical(dto).is_none());
        }
    }

    #[tokio::test]
    async fn constituent_changes_outside_the_sp500_are_not_supported() {
        let err = fetch_index_constituent_changes_response(
            finance_query_base::models::indices::MajorIndex::Nasdaq100,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                err,
                finance_query_base::error::FinanceError::NotSupported { .. }
            ),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn test_sp500_constituents_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/sp500-constituent")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                    {
                        "symbol": "AAPL",
                        "name": "Apple Inc.",
                        "sector": "Information Technology",
                        "subSector": "Technology Hardware",
                        "headQuarter": "Cupertino, CA",
                        "dateFirstAdded": "1982-11-30",
                        "cik": "0000320193",
                        "founded": "1976"
                    }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let result: Vec<IndexConstituentDTO> =
            client.get("/stable/sp500-constituent", &[]).await.unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].symbol.as_deref(), Some("AAPL"));
        assert_eq!(result[0].sector.as_deref(), Some("Information Technology"));
    }

    /// Mocked HTTP → `Vec<FmpQuoteDTO>` → `index_quote_to_canonical`, covering
    /// the full `fetch_canonical_index_quote` pipeline without a network call.
    #[tokio::test]
    async fn test_index_quote_to_canonical_mock() {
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
                    "symbol": "^GSPC",
                    "name": "S&P 500",
                    "price": 4790.61,
                    "change": 20.12,
                    "changesPercentage": 0.42
                }])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let quotes: Vec<FmpQuoteDTO> = client.get("/stable/quote", &[]).await.unwrap();

        let quote = index_quote_to_canonical("^GSPC", quotes).unwrap();
        assert_eq!(quote.symbol, "^GSPC");
        assert_eq!(quote.name.as_deref(), Some("S&P 500"));
        assert_eq!(quote.price, Some(4790.61));
        assert_eq!(quote.change, Some(20.12));
        assert_eq!(quote.change_percent, Some(0.42));
    }

    #[test]
    fn an_empty_index_quote_reply_is_symbol_not_found() {
        assert!(matches!(
            index_quote_to_canonical("^NOPE", Vec::new()),
            Err(finance_query_base::error::FinanceError::SymbolNotFound { .. })
        ));
    }
}
