//! Insider trading, congressional trading, and fail-to-deliver endpoints.

use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;
use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;
use finance_query_base::models::filings::{
    Chamber, CongressionalTrade, FailToDeliver, InsiderTrade,
};

use crate::adapters::fmp::build_client;

// ============================================================================
// Response types
// ============================================================================

/// Insider trading transaction record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
#[doc(hidden)]
pub struct InsiderTradeDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Filing date.
    #[serde(rename = "filingDate")]
    pub filing_date: Option<String>,
    /// Transaction date.
    #[serde(rename = "transactionDate")]
    pub transaction_date: Option<String>,
    /// Reporting CIK.
    #[serde(rename = "reportingCik")]
    pub reporting_cik: Option<String>,
    /// Reporting person name.
    #[serde(rename = "reportingName")]
    pub reporting_name: Option<String>,
    /// Transaction type (e.g., "P-Purchase", "S-Sale").
    #[serde(rename = "transactionType")]
    pub transaction_type: Option<String>,
    /// Number of securities transacted.
    #[serde(rename = "securitiesTransacted")]
    pub securities_transacted: Option<f64>,
    /// Price per share.
    pub price: Option<f64>,
    /// Securities owned after transaction.
    #[serde(rename = "securitiesOwned")]
    pub securities_owned: Option<f64>,
    /// Reporting owner's relationship to the issuer (e.g. "officer", "director").
    #[serde(rename = "typeOfOwner")]
    pub type_of_owner: Option<String>,
    /// Link to SEC filing (`url` on the stable endpoints, `link` on the legacy ones).
    #[serde(alias = "url")]
    pub link: Option<String>,
}

/// Fail-to-deliver record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FailToDeliverDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Date (YYYY-MM-DD).
    pub date: Option<String>,
    /// Quantity of fails.
    pub quantity: Option<f64>,
    /// Price.
    pub price: Option<f64>,
    /// Security name.
    pub name: Option<String>,
    /// Description.
    pub description: Option<String>,
}

/// Congressional (House or Senate) trading record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CongressionalTradeDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Transaction date.
    #[serde(rename = "transactionDate")]
    pub transaction_date: Option<String>,
    /// Disclosure date.
    #[serde(rename = "disclosureDate")]
    pub disclosure_date: Option<String>,
    /// First name.
    #[serde(rename = "firstName")]
    pub first_name: Option<String>,
    /// Last name.
    #[serde(rename = "lastName")]
    pub last_name: Option<String>,
    /// Office.
    pub office: Option<String>,
    /// District.
    pub district: Option<String>,
    /// Transaction type.
    #[serde(rename = "type")]
    pub trade_type: Option<String>,
    /// Amount range.
    pub amount: Option<String>,
    /// Asset description.
    #[serde(rename = "assetDescription")]
    pub asset_description: Option<String>,
    /// Link to filing.
    pub link: Option<String>,
}

// ============================================================================
// Public API
// ============================================================================

/// Fetch insider trading transactions for a symbol.
pub async fn insider_trading(symbol: &str, limit: u32) -> Result<Vec<InsiderTradeDTO>> {
    let client = build_client()?;
    let limit_str = limit.to_string();
    client
        .get(
            "/stable/insider-trading/search",
            &[("symbol", symbol), ("limit", &limit_str)],
        )
        .await
}

/// Fetch fail-to-deliver data for a symbol. FMP has not published a
/// `/stable` replacement for this endpoint.
pub async fn fail_to_deliver(symbol: &str) -> Result<Vec<FailToDeliverDTO>> {
    let client = build_client()?;
    client
        .get("/api/v4/fail_to_deliver", &[("symbol", symbol)])
        .await
}

/// Fetch a symbol's trades from one chamber's endpoint.
pub async fn congressional_trading(path: &str, symbol: &str) -> Result<Vec<CongressionalTradeDTO>> {
    let client = build_client()?;
    client.get(path, &[("symbol", symbol)]).await
}

/// The insider's relationship to the issuer, read from FMP's `typeOfOwner`,
/// which lists roles such as `"director, officer: Chief Executive Officer"`
/// or `"10 percent owner"`.
struct OwnerRoles {
    is_director: bool,
    is_officer: bool,
    is_ten_percent_owner: bool,
    officer_title: Option<String>,
}

fn owner_roles(type_of_owner: &str) -> OwnerRoles {
    let mut roles = OwnerRoles {
        is_director: false,
        is_officer: false,
        is_ten_percent_owner: false,
        officer_title: None,
    };
    for role in type_of_owner.split(',').map(str::trim) {
        let lower = role.to_ascii_lowercase();
        if lower.starts_with("director") {
            roles.is_director = true;
        } else if lower.starts_with("officer") {
            roles.is_officer = true;
            roles.officer_title = role
                .split_once(':')
                .map(|(_, title)| title.trim())
                .filter(|title| !title.is_empty())
                .map(str::to_string);
        } else if lower.starts_with("10 percent owner") || lower.starts_with("10% owner") {
            roles.is_ten_percent_owner = true;
        }
    }
    roles
}

/// FMP has no form type, accession number, or derivative flag, so those stay
/// `None`; `transaction_code` is `transaction_type`'s letter prefix.
fn to_insider_trade(dto: InsiderTradeDTO) -> InsiderTrade {
    let roles = dto
        .type_of_owner
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(owner_roles);
    init!(InsiderTrade {
        symbol: dto.symbol,
        insider_name: dto.reporting_name,
        insider_cik: dto.reporting_cik.and_then(|cik| cik.parse().ok()),
        is_director: roles.as_ref().map(|r| r.is_director),
        is_officer: roles.as_ref().map(|r| r.is_officer),
        is_ten_percent_owner: roles.as_ref().map(|r| r.is_ten_percent_owner),
        officer_title: roles.and_then(|r| r.officer_title),
        transaction_code: dto
            .transaction_type
            .as_deref()
            .and_then(|t| t.split('-').next())
            .and_then(|c| c.parse().ok()),
        url: dto.link,
        filing_date: dto.filing_date.as_deref().and_then(parse_date),
        transaction_date: dto.transaction_date.as_deref().and_then(parse_date),
        shares: dto.securities_transacted,
        price_per_share: dto.price,
        shares_owned_after: dto.securities_owned,
        ..Default::default()
    })
}

/// Fetch canonical insider transactions for a symbol.
pub async fn fetch_insider_trades_response(symbol: &str, limit: u32) -> Result<Vec<InsiderTrade>> {
    Ok(insider_trading(symbol, limit)
        .await?
        .into_iter()
        .map(to_insider_trade)
        .collect())
}

fn to_congressional_trade(dto: CongressionalTradeDTO, chamber: Chamber) -> CongressionalTrade {
    let (amount_low, amount_high) = dto
        .amount
        .as_deref()
        .map(CongressionalTrade::amount_range)
        .unwrap_or_default();
    init!(CongressionalTrade {
        symbol: dto.symbol,
        first_name: dto.first_name,
        last_name: dto.last_name,
        office: dto.office,
        chamber: Some(chamber),
        district: dto.district,
        trade_type: dto.trade_type.and_then(|t| t.parse().ok()),
        amount_low,
        amount_high,
        amount: dto.amount,
        asset_description: dto.asset_description,
        transaction_date: dto.transaction_date.as_deref().and_then(parse_date),
        disclosure_date: dto.disclosure_date.as_deref().and_then(parse_date),
        link: dto.link,
    })
}

/// Fetch canonical congressional trades for a symbol, newest first.
pub async fn fetch_congressional_trades_response(symbol: &str) -> Result<Vec<CongressionalTrade>> {
    let (house, senate) = tokio::try_join!(
        congressional_trading("/stable/house-trades", symbol),
        congressional_trading("/stable/senate-trades", symbol),
    )?;
    let house = house
        .into_iter()
        .map(|dto| to_congressional_trade(dto, Chamber::House));
    let senate = senate
        .into_iter()
        .map(|dto| to_congressional_trade(dto, Chamber::Senate));
    let mut trades: Vec<_> = house.chain(senate).collect();
    trades.sort_by_key(|t| std::cmp::Reverse(t.transaction_date));
    Ok(trades)
}

fn to_fail_to_deliver(dto: FailToDeliverDTO) -> FailToDeliver {
    init!(FailToDeliver {
        symbol: dto.symbol,
        date: dto.date.as_deref().and_then(parse_date),
        quantity: dto.quantity,
        price: dto.price,
        name: dto.name,
        description: dto.description,
    })
}

/// Fetch canonical fails-to-deliver data for a symbol.
pub async fn fetch_fails_to_deliver_response(symbol: &str) -> Result<Vec<FailToDeliver>> {
    Ok(fail_to_deliver(symbol)
        .await?
        .into_iter()
        .map(to_fail_to_deliver)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::models::filings::{TradeType, TransactionCode};

    #[test]
    fn maps_insider_trade_fields() {
        let dto: InsiderTradeDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "filingDate": "2024-01-16",
            "transactionDate": "2024-01-12",
            "reportingCik": "0001234567",
            "reportingName": "Cook Timothy D",
            "transactionType": "S-Sale",
            "securitiesTransacted": 50000.0,
            "price": 185.50,
            "securitiesOwned": 3200000.0,
            "link": "https://sec.gov/example",
            "typeOfOwner": "officer"
        }))
        .unwrap();

        let out = to_insider_trade(dto);
        assert_eq!(out.symbol.as_deref(), Some("AAPL"));
        assert_eq!(out.insider_name.as_deref(), Some("Cook Timothy D"));
        assert_eq!(
            out.filing_date,
            chrono::NaiveDate::from_ymd_opt(2024, 1, 16)
        );
        assert_eq!(out.transaction_code, Some(TransactionCode::Sale));
        assert_eq!(out.shares, Some(50000.0));
        assert_eq!(out.shares_owned_after, Some(3200000.0));
        assert_eq!(out.officer_title, None);
        assert_eq!(out.is_officer, Some(true));
        assert_eq!(out.is_director, Some(false));
        assert_eq!(out.form_type, None);
    }

    #[test]
    fn reads_every_role_in_type_of_owner() {
        let roles = owner_roles("director, officer: Chief Executive Officer, 10 percent owner");
        assert!(roles.is_director && roles.is_officer && roles.is_ten_percent_owner);
        assert_eq!(
            roles.officer_title.as_deref(),
            Some("Chief Executive Officer")
        );

        let roles = owner_roles("10 percent owner");
        assert!(!roles.is_director && !roles.is_officer && roles.is_ten_percent_owner);
    }

    #[test]
    fn maps_congressional_trade_fields() {
        let dto: CongressionalTradeDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "transactionDate": "2024-01-10",
            "disclosureDate": "2024-01-20",
            "firstName": "John",
            "lastName": "Doe",
            "office": "Senate",
            "type": "Purchase",
            "amount": "$1,001 - $15,000"
        }))
        .unwrap();

        let out = to_congressional_trade(dto, Chamber::Senate);
        assert_eq!(out.last_name.as_deref(), Some("Doe"));
        assert_eq!(out.trade_type, Some(TradeType::Purchase));
        assert_eq!(out.amount.as_deref(), Some("$1,001 - $15,000"));
    }

    #[test]
    fn maps_fail_to_deliver_fields() {
        let dto: FailToDeliverDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "date": "2024-01-15",
            "quantity": 1200.0,
            "price": 185.50
        }))
        .unwrap();

        let out = to_fail_to_deliver(dto);
        assert_eq!(out.symbol.as_deref(), Some("AAPL"));
        assert_eq!(out.quantity, Some(1200.0));
    }

    #[test]
    fn reads_the_filing_link_from_url() {
        let dto: InsiderTradeDTO = serde_json::from_value(serde_json::json!({
            "symbol": "AAPL",
            "url": "https://www.sec.gov/Archives/edgar/data/320193/example.htm"
        }))
        .unwrap();

        assert_eq!(
            to_insider_trade(dto).url.as_deref(),
            Some("https://www.sec.gov/Archives/edgar/data/320193/example.htm")
        );
    }

    #[tokio::test]
    async fn test_insider_trading_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/insider-trading/search")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apikey".into(), "test-key".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "AAPL".into()),
                mockito::Matcher::UrlEncoded("limit".into(), "10".into()),
            ]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                    {
                        "symbol": "AAPL",
                        "filingDate": "2024-01-15",
                        "transactionDate": "2024-01-12",
                        "reportingCik": "0001234567",
                        "reportingName": "Cook Timothy D",
                        "transactionType": "S-Sale",
                        "securitiesTransacted": 50000.0,
                        "price": 185.50,
                        "securitiesOwned": 3200000.0,
                        "typeOfOwner": "officer"
                    }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let resp: Vec<InsiderTradeDTO> = client
            .get(
                "/stable/insider-trading/search",
                &[("symbol", "AAPL"), ("limit", "10")],
            )
            .await
            .unwrap();
        assert_eq!(resp.len(), 1);
        assert_eq!(resp[0].reporting_name.as_deref(), Some("Cook Timothy D"));
        assert!((resp[0].price.unwrap() - 185.50).abs() < 0.01);
    }

    #[tokio::test]
    async fn test_congressional_trading_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/senate-trades")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apikey".into(), "test-key".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "AAPL".into()),
            ]))
            .with_status(200)
            .with_body(
                serde_json::json!([
                    {
                        "symbol": "AAPL",
                        "transactionDate": "2024-01-10",
                        "disclosureDate": "2024-01-20",
                        "firstName": "John",
                        "lastName": "Doe",
                        "office": "Senate",
                        "type": "Purchase",
                        "amount": "$1,001 - $15,000"
                    }
                ])
                .to_string(),
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let resp: Vec<CongressionalTradeDTO> = client
            .get("/stable/senate-trades", &[("symbol", "AAPL")])
            .await
            .unwrap();
        assert_eq!(resp.len(), 1);
        assert_eq!(resp[0].last_name.as_deref(), Some("Doe"));
    }

    async fn congressional_trades_from(
        house_status: usize,
        senate_status: usize,
    ) -> Result<Vec<CongressionalTrade>> {
        let mut server = mockito::Server::new_async().await;
        for (path, status, name, date) in [
            ("/stable/house-trades", house_status, "Roe", "2024-01-05"),
            ("/stable/senate-trades", senate_status, "Doe", "2024-01-10"),
        ] {
            server
                .mock("GET", path)
                .match_query(mockito::Matcher::UrlEncoded("symbol".into(), "AAPL".into()))
                .with_status(status)
                .with_body(
                    serde_json::json!([
                        { "symbol": "AAPL", "lastName": name, "transactionDate": date }
                    ])
                    .to_string(),
                )
                .create_async()
                .await;
        }
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            "test-key".into(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some(server.url());
        let keys = std::sync::Arc::new([("fmp", key)].into_iter().collect());
        finance_query_base::support::keys::scope(keys, fetch_congressional_trades_response("AAPL"))
            .await
    }

    #[tokio::test]
    async fn congressional_trades_merge_both_chambers_newest_first() {
        let trades = congressional_trades_from(200, 200).await.unwrap();

        let rows: Vec<_> = trades
            .iter()
            .map(|t| (t.last_name.as_deref(), t.chamber))
            .collect();
        assert_eq!(
            rows,
            [
                (Some("Doe"), Some(Chamber::Senate)),
                (Some("Roe"), Some(Chamber::House)),
            ]
        );
    }

    #[tokio::test]
    async fn congressional_trades_fail_when_the_house_request_fails() {
        let result = congressional_trades_from(500, 200).await;

        assert!(result.is_err(), "{result:?}");
    }

    #[tokio::test]
    async fn congressional_trades_fail_when_the_senate_request_fails() {
        let result = congressional_trades_from(200, 500).await;

        assert!(result.is_err(), "{result:?}");
    }
}
