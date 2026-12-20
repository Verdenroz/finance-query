//! Reference data endpoints: tickers, exchanges, conditions, market holidays, market status.

use finance_query_base::init;
use finance_query_base::support::common::dates::{midnight_epoch, parse_date, parse_instant};
use finance_query_base::support::common::numbers::parse_cik;
use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;
use finance_query_base::models::corporate::recommendation::SimilarSymbol;
use finance_query_base::support::common::encode_path_segment;

use super::build_client;
use super::models::PaginatedResponseDTO;

mod listings;
pub(crate) use listings::{
    fetch_stock_listings_page, fetch_stock_types, fetch_symbol_details_at, fetch_ticker_changes,
};

/// Ticker reference entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TickerRefDTO {
    /// Ticker symbol.
    pub ticker: Option<String>,
    /// Security name.
    pub name: Option<String>,
    /// Market (e.g., `"stocks"`, `"crypto"`, `"fx"`).
    pub market: Option<String>,
    /// Locale (e.g., `"us"`).
    pub locale: Option<String>,
    /// Primary exchange.
    pub primary_exchange: Option<String>,
    /// Asset type.
    #[serde(rename = "type")]
    pub asset_type: Option<String>,
    /// Whether the ticker is active.
    pub active: Option<bool>,
    /// Currency name: a code such as `usd` for stocks, a full name for crypto and forex.
    pub currency_name: Option<String>,
    /// Currency code (e.g., `"USD"`), present for crypto and forex.
    pub currency_symbol: Option<String>,
    /// CIK number.
    pub cik: Option<String>,
    /// Composite FIGI.
    pub composite_figi: Option<String>,
    /// Share class FIGI.
    pub share_class_figi: Option<String>,
    /// Last updated date.
    pub last_updated_utc: Option<String>,
    /// Listing date.
    pub list_date: Option<String>,
    /// Delisting timestamp.
    pub delisted_utc: Option<String>,
}

/// Detailed ticker overview.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TickerDetailsDTO {
    /// Composite security identifier.
    pub composite_figi: Option<String>,
    /// Share-class identifier.
    pub share_class_figi: Option<String>,
    /// Delisting timestamp.
    pub delisted_utc: Option<String>,
    /// Ticker symbol.
    pub ticker: Option<String>,
    /// Company name.
    pub name: Option<String>,
    /// Market.
    pub market: Option<String>,
    /// Locale.
    pub locale: Option<String>,
    /// Primary exchange.
    pub primary_exchange: Option<String>,
    /// Asset type.
    #[serde(rename = "type")]
    pub asset_type: Option<String>,
    /// Active.
    pub active: Option<bool>,
    /// Currency.
    pub currency_name: Option<String>,
    /// CIK.
    pub cik: Option<String>,
    /// SIC code.
    pub sic_code: Option<String>,
    /// SIC description.
    pub sic_description: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Homepage URL.
    pub homepage_url: Option<String>,
    /// Total employees.
    pub total_employees: Option<u64>,
    /// Market cap.
    pub market_cap: Option<f64>,
    /// Phone number.
    pub phone_number: Option<String>,
    /// Address.
    pub address: Option<serde_json::Value>,
    /// Branding (logo, icon).
    pub branding: Option<serde_json::Value>,
    /// List date.
    pub list_date: Option<String>,
    /// Share class shares outstanding.
    pub share_class_shares_outstanding: Option<f64>,
    /// Weighted shares outstanding.
    pub weighted_shares_outstanding: Option<f64>,
}

/// Ticker details response wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TickerDetailsResponseDTO {
    /// Request ID.
    pub request_id: Option<String>,
    /// Status.
    pub status: Option<String>,
    /// Ticker details.
    pub results: Option<TickerDetailsDTO>,
}

/// Related ticker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RelatedTickerDTO {
    /// Ticker symbol.
    pub ticker: Option<String>,
}

/// Exchange.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Exchange {
    /// Exchange ID.
    pub id: Option<i64>,
    /// Exchange type.
    #[serde(rename = "type")]
    pub exchange_type: Option<String>,
    /// Asset class.
    pub asset_class: Option<String>,
    /// Locale.
    pub locale: Option<String>,
    /// Exchange name.
    pub name: Option<String>,
    /// MIC code.
    pub mic: Option<String>,
    /// Operating MIC.
    pub operating_mic: Option<String>,
    /// Participant ID.
    pub participant_id: Option<String>,
    /// URL.
    pub url: Option<String>,
}

/// Market holiday.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MarketHolidayDTO {
    /// Holiday name.
    pub name: Option<String>,
    /// Date.
    pub date: Option<String>,
    /// Exchange (e.g., `"NYSE"`, `"NASDAQ"`).
    pub exchange: Option<String>,
    /// Status (e.g., `"closed"`, `"early-close"`).
    pub status: Option<String>,
    /// Open time on an early-close day, an RFC 3339 UTC instant.
    pub open: Option<String>,
    /// Close time on an early-close day, an RFC 3339 UTC instant.
    pub close: Option<String>,
}

/// Fetch all tickers.
///
/// * `params` - Query params: `type`, `market`, `exchange`, `cusip`, `cik`, `active`, `sort`, `order`, `limit`, `search`
pub async fn all_tickers(params: &[(&str, &str)]) -> Result<PaginatedResponseDTO<TickerRefDTO>> {
    let client = build_client()?;
    client.get("/v3/reference/tickers", params).await
}

/// Fetch detailed ticker information.
pub async fn ticker_details(ticker: &str) -> Result<TickerDetailsResponseDTO> {
    let client = build_client()?;
    let path = format!("/v3/reference/tickers/{}", encode_path_segment(ticker));
    client
        .get_as(&path, &[], "ticker_details", "ticker details")
        .await
}

/// Fetch related tickers.
pub async fn related_tickers(ticker: &str) -> Result<PaginatedResponseDTO<RelatedTickerDTO>> {
    let client = build_client()?;
    let path = format!("/v1/related-companies/{}", encode_path_segment(ticker));
    client.get(&path, &[]).await
}

/// Fetch similar/recommended symbols (canonical) for a stock ticker.
pub async fn fetch_similar_symbols_response(
    symbol: &str,
    _limit: u32,
) -> Result<Vec<SimilarSymbol>> {
    let paginated = related_tickers(symbol).await?;
    Ok(paginated
        .results
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            Some(init!(SimilarSymbol {
                symbol: r.ticker?,
                score: None,
            }))
        })
        .collect())
}

/// Search tickers and return provider-neutral matches.
pub async fn fetch_symbol_search_response(
    query: &str,
    limit: u32,
) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
    let limit_str = limit.to_string();
    let paginated =
        all_tickers(&[("search", query), ("active", "true"), ("limit", &limit_str)]).await?;
    Ok(paginated
        .results
        .unwrap_or_default()
        .into_iter()
        .filter_map(ticker_to_match)
        .collect())
}

fn ticker_to_match(
    t: TickerRefDTO,
) -> Option<finance_query_base::models::discovery::reference::SymbolMatch> {
    use finance_query_base::models::discovery::reference::SymbolMatch;
    Some(init!(SymbolMatch {
        symbol: t.ticker?,
        id: None,
        name: t.name,
        exchange: t.primary_exchange,
        asset_type: t.asset_type,
        currency: t.currency_symbol.or_else(|| {
            t.currency_name
                .filter(|c| c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic()))
                .map(|c| c.to_uppercase())
        }),
        active: t.active,
        market_cap_rank: None,
        thumbnail: None,
        image: None,
        ipo_date: None,
        delisted_date: None,
    }))
}

/// Fetch detailed reference data for a ticker (canonical).
pub async fn fetch_symbol_details_response(
    symbol: &str,
) -> Result<finance_query_base::models::discovery::reference::SymbolDetails> {
    let resp = ticker_details(symbol).await?;
    details_to_canonical(symbol, resp)
}

/// Massive reports a delisting as an RFC 3339 instant or a bare date; a date reads as its UTC midnight.
pub(super) fn delisting_seconds(value: &str) -> Option<i64> {
    parse_instant(value).or_else(|| parse_date(value).map(midnight_epoch))
}

pub(super) fn details_to_canonical(
    symbol: &str,
    resp: TickerDetailsResponseDTO,
) -> Result<finance_query_base::SymbolDetails> {
    use finance_query_base::SymbolDetails;
    let d = resp.results.ok_or_else(|| {
        finance_query_base::error::FinanceError::response_structure(
            "results",
            format!("No ticker details returned for {symbol}"),
        )
    })?;
    Ok(init!(SymbolDetails {
        symbol: d.ticker.unwrap_or_else(|| symbol.to_string()),
        name: d.name,
        description: d.description,
        exchange: d.primary_exchange,
        asset_type: d.asset_type,
        cik: d.cik.as_deref().and_then(parse_cik),
        sic_code: d.sic_code,
        sic_description: d.sic_description,
        homepage_url: d.homepage_url,
        employees: d.total_employees,
        market_cap: d.market_cap,
        list_date: d.list_date.as_deref().and_then(parse_date),
        shares_outstanding: d
            .weighted_shares_outstanding
            .or(d.share_class_shares_outstanding)
            .map(|v| v.round() as i64),
        composite_figi: d.composite_figi,
        share_class_figi: d.share_class_figi,
        active: d.active,
        delisted_at: d.delisted_utc.as_deref().and_then(delisting_seconds),
        provider_id: Some(finance_query_base::Provider::Massive),
    }))
}

/// Fetch the tradable exchange listing (canonical).
pub async fn fetch_exchanges_response()
-> Result<Vec<finance_query_base::models::discovery::reference::ExchangeInfo>> {
    use finance_query_base::models::discovery::reference::ExchangeInfo;
    let paginated = exchanges(&[]).await?;
    Ok(paginated
        .results
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            init!(ExchangeInfo {
                id: e.id,
                name: e.name,
                mic: e.mic,
                operating_mic: e.operating_mic,
                asset_class: e.asset_class,
                locale: e.locale,
                exchange_type: e.exchange_type,
                url: e.url,
            })
        })
        .collect())
}

/// Fetch exchanges list.
pub async fn exchanges(params: &[(&str, &str)]) -> Result<PaginatedResponseDTO<Exchange>> {
    let client = build_client()?;
    client.get("/v3/reference/exchanges", params).await
}

/// Fetch upcoming market holidays.
pub async fn market_holidays() -> Result<Vec<MarketHolidayDTO>> {
    let client = build_client()?;
    client
        .get_as(
            "/v1/marketstatus/upcoming",
            &[],
            "market_holidays",
            "market holidays",
        )
        .await
}

/// Fetch upcoming market holidays as canonical calendar entries.
pub async fn fetch_market_holidays_response()
-> Result<Vec<finance_query_base::models::calendar::market::MarketCalendarEntry>> {
    Ok(market_holidays()
        .await?
        .into_iter()
        .map(holiday_to_canonical)
        .collect())
}

/// Convert one holiday DTO into a canonical calendar entry.
fn holiday_to_canonical(
    h: MarketHolidayDTO,
) -> finance_query_base::models::calendar::market::MarketCalendarEntry {
    use finance_query_base::models::calendar::market::{CalendarDetail, MarketCalendarEntry};
    MarketCalendarEntry::new(
        None,
        h.date.as_deref().and_then(parse_date),
        init!(<CalendarDetail>::MarketHoliday {
            name: h.name,
            exchange: h.exchange,
            status: h.status.and_then(|s| s.parse().ok()),
            market_state: None,
            open: h.open.as_deref().and_then(new_york_wall_clock),
            close: h.close.as_deref().and_then(new_york_wall_clock),
        }),
    )
}

/// Massive lists US exchanges only. Early-close hours arrive as UTC instants,
/// zone-less New York datetimes or bare times of day.
fn new_york_wall_clock(value: &str) -> Option<String> {
    use chrono::{NaiveDateTime, NaiveTime};
    let time = match parse_instant(value) {
        Some(epoch) => chrono::DateTime::from_timestamp(epoch, 0)?
            .with_timezone(&chrono_tz::America::New_York)
            .time(),
        None => ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"]
            .iter()
            .find_map(|f| NaiveDateTime::parse_from_str(value, f).ok())
            .map(|t| t.time())
            .or_else(|| {
                ["%H:%M:%S", "%H:%M"]
                    .iter()
                    .find_map(|f| NaiveTime::parse_from_str(value, f).ok())
            })?,
    };
    Some(time.format("%H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delistings_read_as_epoch_seconds() {
        assert_eq!(
            delisting_seconds("2022-11-08T00:00:00Z"),
            Some(1_667_865_600)
        );
        assert_eq!(delisting_seconds("2022-11-08"), Some(1_667_865_600));
        assert_eq!(delisting_seconds("soon"), None);
    }

    #[test]
    fn search_matches_carry_an_uppercase_currency() {
        let ticker: TickerRefDTO = serde_json::from_value(serde_json::json!({
            "ticker": "AAPL",
            "name": "Apple Inc.",
            "market": "stocks",
            "locale": "us",
            "primary_exchange": "XNAS",
            "type": "CS",
            "active": true,
            "currency_name": "usd"
        }))
        .unwrap();
        let found = ticker_to_match(ticker).unwrap();
        assert_eq!(found.currency.as_deref(), Some("USD"));
    }

    #[test]
    fn crypto_search_matches_take_the_currency_code() {
        let row = |symbol: serde_json::Value| -> TickerRefDTO {
            serde_json::from_value(serde_json::json!({
                "ticker": "X:BTCUSD",
                "name": "Bitcoin - United States dollar",
                "market": "crypto",
                "locale": "global",
                "active": true,
                "currency_name": "United States dollar",
                "currency_symbol": symbol,
                "base_currency_name": "Bitcoin",
                "base_currency_symbol": "BTC"
            }))
            .unwrap()
        };
        let found = ticker_to_match(row(serde_json::json!("USD"))).unwrap();
        assert_eq!(found.currency.as_deref(), Some("USD"));
        let unnamed = ticker_to_match(row(serde_json::Value::Null)).unwrap();
        assert_eq!(unnamed.currency, None);
    }

    #[test]
    fn holiday_maps_to_calendar_entry() {
        use finance_query_base::models::calendar::market::{CalendarDetail, HolidayStatus};
        let entry = holiday_to_canonical(
            serde_json::from_value(serde_json::json!({
                "name": "Thanksgiving",
                "date": "2026-11-26",
                "exchange": "NYSE",
                "status": "closed"
            }))
            .unwrap(),
        );
        assert_eq!(entry.date, chrono::NaiveDate::from_ymd_opt(2026, 11, 26));
        assert!(entry.symbol.is_none());
        match entry.detail {
            CalendarDetail::MarketHoliday {
                name,
                exchange,
                status,
                open,
                close,
                ..
            } => {
                assert_eq!(name.as_deref(), Some("Thanksgiving"));
                assert_eq!(exchange.as_deref(), Some("NYSE"));
                assert_eq!(status, Some(HolidayStatus::Closed));
                assert!(open.is_none() && close.is_none());
            }
            other => panic!("wrong detail: {other:?}"),
        }
    }

    #[test]
    fn early_close_times_are_new_york_wall_clock() {
        use finance_query_base::models::calendar::market::CalendarDetail;
        let entry = holiday_to_canonical(
            serde_json::from_value(serde_json::json!({
                "close": "2020-11-27T18:00:00.000Z",
                "date": "2020-11-27",
                "exchange": "NYSE",
                "name": "Thanksgiving",
                "open": "2020-11-27T14:30:00.000Z",
                "status": "early-close"
            }))
            .unwrap(),
        );
        let CalendarDetail::MarketHoliday { open, close, .. } = entry.detail else {
            panic!("wrong detail: {:?}", entry.detail);
        };
        assert_eq!(open.as_deref(), Some("09:30"));
        assert_eq!(close.as_deref(), Some("13:00"));
    }

    #[test]
    fn early_close_times_without_a_zone_are_taken_as_new_york() {
        assert_eq!(
            new_york_wall_clock("2020-11-27T13:00:00").as_deref(),
            Some("13:00")
        );
        assert_eq!(
            new_york_wall_clock("2020-11-27 09:30:00").as_deref(),
            Some("09:30")
        );
        assert_eq!(new_york_wall_clock("13:00:00").as_deref(), Some("13:00"));
        assert_eq!(new_york_wall_clock("13:00").as_deref(), Some("13:00"));
        assert_eq!(new_york_wall_clock("early"), None);
    }

    #[tokio::test]
    async fn test_ticker_details_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v3/reference/tickers/AAPL")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apiKey".into(), "test-key".into()),
            ]))
            .with_status(200)
            .with_body(serde_json::json!({
                "request_id": "abc",
                "status": "OK",
                "results": {
                    "ticker": "AAPL",
                    "name": "Apple Inc.",
                    "market": "stocks",
                    "locale": "us",
                    "primary_exchange": "XNAS",
                    "type": "CS",
                    "active": true,
                    "currency_name": "usd",
                    "market_cap": 2850000000000.0,
                    "description": "Apple Inc. designs, manufactures, and markets smartphones..."
                }
            }).to_string())
            .create_async().await;

        let client = super::super::build_test_client(&server.url()).unwrap();
        let json = client
            .get_raw("/v3/reference/tickers/AAPL", &[])
            .await
            .unwrap();
        let resp: TickerDetailsResponseDTO = serde_json::from_value(json).unwrap();
        let details = resp.results.unwrap();
        assert_eq!(details.name.as_deref(), Some("Apple Inc."));
        assert_eq!(details.ticker.as_deref(), Some("AAPL"));
        assert!((details.market_cap.unwrap() - 2850000000000.0).abs() < 1.0);
    }
}
