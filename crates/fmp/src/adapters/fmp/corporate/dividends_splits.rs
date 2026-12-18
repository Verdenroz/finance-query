//! Dividend and stock split history endpoints.

use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;

use crate::adapters::fmp::build_client;

// ============================================================================
// Response types
// ============================================================================

/// A single historical dividend record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DividendHistoryDTO {
    /// Ex-dividend date (YYYY-MM-DD).
    pub date: Option<String>,
    /// Human-readable label.
    pub label: Option<String>,
    /// Adjusted dividend amount.
    #[serde(rename = "adjDividend")]
    pub adj_dividend: Option<f64>,
    /// Unadjusted dividend amount.
    pub dividend: Option<f64>,
    /// Record date.
    #[serde(rename = "recordDate")]
    pub record_date: Option<String>,
    /// Payment date.
    #[serde(rename = "paymentDate")]
    pub payment_date: Option<String>,
    /// Declaration date.
    #[serde(rename = "declarationDate")]
    pub declaration_date: Option<String>,
}

/// Historical dividend response wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DividendHistoryResponseDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Dividend history records.
    pub historical: Vec<DividendHistoryDTO>,
}

/// A single historical stock split record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SplitHistoryDTO {
    /// Split date (YYYY-MM-DD).
    pub date: Option<String>,
    /// Human-readable label.
    pub label: Option<String>,
    /// Split numerator.
    pub numerator: Option<f64>,
    /// Split denominator.
    pub denominator: Option<f64>,
}

/// Historical stock split response wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SplitHistoryResponseDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Split history records.
    pub historical: Vec<SplitHistoryDTO>,
}

// ============================================================================
// Canonical conversion functions
// ============================================================================

/// Convert dividend and split DTOs into a canonical ChartEvents.
fn dividends_splits_to_events(
    divs: DividendHistoryResponseDTO,
    splits: SplitHistoryResponseDTO,
) -> finance_query_base::models::chart::events::ChartEvents {
    use finance_query_base::init;
    use finance_query_base::models::chart::events::{ChartEvents, Dividend, Split};
    let dividends = divs
        .historical
        .into_iter()
        .filter_map(|d| {
            let ts = chrono::NaiveDate::parse_from_str(d.date.as_deref()?, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)?
                .and_utc()
                .timestamp();
            Some(Dividend::__new(ts, d.adj_dividend.or(d.dividend)?, None))
        })
        .collect();
    let splits = splits
        .historical
        .into_iter()
        .filter_map(|s| {
            let ts = chrono::NaiveDate::parse_from_str(s.date.as_deref()?, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)?
                .and_utc()
                .timestamp();
            let (numerator, denominator) = (s.numerator?, s.denominator?);
            Some(init!(Split {
                timestamp: ts,
                numerator,
                denominator,
                ratio: format!("{}:{}", numerator, denominator),
                provider_id: None,
            }))
        })
        .collect();
    ChartEvents::from_parts(dividends, splits, Vec::new())
}

/// Fetch canonical chart events (dividends + splits) for a symbol.
pub async fn fetch_canonical_events(
    symbol: &str,
) -> Result<finance_query_base::models::chart::events::ChartEvents> {
    let divs = historical_dividends(symbol).await?;
    let splits = historical_splits(symbol).await?;
    Ok(dividends_splits_to_events(divs, splits))
}

// ============================================================================
// Public API
// ============================================================================

/// Fetch historical dividend data for a symbol.
pub async fn historical_dividends(symbol: &str) -> Result<DividendHistoryResponseDTO> {
    let client = build_client()?;
    let historical = client
        .get("/stable/dividends", &[("symbol", symbol)])
        .await?;
    Ok(DividendHistoryResponseDTO {
        symbol: Some(symbol.to_string()),
        historical,
    })
}

/// Fetch historical stock split data for a symbol.
pub async fn historical_splits(symbol: &str) -> Result<SplitHistoryResponseDTO> {
    let client = build_client()?;
    let historical = client.get("/stable/splits", &[("symbol", symbol)]).await?;
    Ok(SplitHistoryResponseDTO {
        symbol: Some(symbol.to_string()),
        historical,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_without_amounts_or_ratios_are_dropped() {
        let divs: DividendHistoryResponseDTO = serde_json::from_value(serde_json::json!({
            "historical": [
                {"date": "2024-02-09", "adjDividend": 0.24, "dividend": 0.24},
                {"date": "2023-11-10"}
            ]
        }))
        .unwrap();
        let splits: SplitHistoryResponseDTO = serde_json::from_value(serde_json::json!({
            "historical": [
                {"date": "2020-08-31", "numerator": 4.0, "denominator": 1.0},
                {"date": "2014-06-09", "numerator": 7.0}
            ]
        }))
        .unwrap();

        let events = dividends_splits_to_events(divs, splits);
        assert_eq!(events.to_dividends().len(), 1);
        let splits = events.to_splits();
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].ratio, "4:1");
    }

    #[tokio::test]
    async fn test_historical_dividends_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/dividends")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                        {
                            "date": "2024-02-09",
                            "label": "February 09, 24",
                            "adjDividend": 0.24,
                            "dividend": 0.24,
                            "recordDate": "2024-02-12",
                            "paymentDate": "2024-02-15",
                            "declarationDate": "2024-02-01"
                        }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let path = "/stable/dividends";
        let resp: Vec<DividendHistoryDTO> = client.get(path, &[]).await.unwrap();
        assert_eq!(resp.len(), 1);
        assert!((resp[0].adj_dividend.unwrap() - 0.24).abs() < 0.001);
    }

    #[tokio::test]
    async fn test_historical_splits_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/splits")
            .match_query(mockito::Matcher::AllOf(vec![mockito::Matcher::UrlEncoded(
                "apikey".into(),
                "test-key".into(),
            )]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                        {
                            "date": "2020-08-31",
                            "label": "August 31, 20",
                            "numerator": 4.0,
                            "denominator": 1.0
                        }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let path = "/stable/splits";
        let resp: Vec<SplitHistoryDTO> = client.get(path, &[]).await.unwrap();
        assert_eq!(resp.len(), 1);
        assert!((resp[0].numerator.unwrap() - 4.0).abs() < 0.001);
    }

    #[test]
    fn history_converts_to_sorted_events() {
        let divs: DividendHistoryResponseDTO = serde_json::from_value(serde_json::json!({
            "historical": [
                {"date": "2024-05-10", "dividend": 0.25},
                {"date": "2024-02-09", "adjDividend": 0.24, "dividend": 0.24},
                {"date": null, "dividend": 1.0}
            ]
        }))
        .unwrap();
        let splits: SplitHistoryResponseDTO = serde_json::from_value(serde_json::json!({
            "historical": [{"date": "2020-08-31", "numerator": 4.0, "denominator": 1.0}]
        }))
        .unwrap();

        let events = dividends_splits_to_events(divs, splits);
        let dividends = events.to_dividends();
        let amounts: Vec<_> = dividends.iter().map(|d| d.amount).collect();
        assert_eq!(amounts, [0.24, 0.25]);
        assert_eq!(dividends[0].timestamp, 1_707_436_800);
        let splits = events.to_splits();
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].ratio, "4:1");
        assert_eq!(splits[0].timestamp, 1_598_832_000);
    }
}
