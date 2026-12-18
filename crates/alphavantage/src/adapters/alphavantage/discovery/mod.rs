//! DISCOVERY capability: symbol search and the listed-security universe.

use finance_query_base::init;
use finance_query_base::support::common::dates::parse_date;
use std::collections::BTreeSet;

use crate::adapters::alphavantage::models::{ListingEntryDTO, SymbolMatchDTO};
use finance_query_base::error::Result;
use finance_query_base::models::discovery::reference::{ExchangeInfo, SymbolMatch};

/// `SYMBOL_SEARCH` names a region (`"United Kingdom"`), not a listing venue, so
/// `exchange` stays `None`.
pub(crate) fn to_symbol_match(dto: SymbolMatchDTO) -> SymbolMatch {
    init!(SymbolMatch {
        symbol: dto.symbol,
        id: None,
        name: Some(dto.name),
        exchange: None,
        asset_type: Some(dto.asset_type),
        currency: Some(dto.currency),
        // SYMBOL_SEARCH only returns tradable symbols, so a hit is active.
        active: Some(true),
        market_cap_rank: None,
        thumbnail: None,
        image: None,
        ipo_date: None,
        delisted_date: None,
    })
}

/// Search Alpha Vantage's symbol universe.
pub async fn fetch_symbol_search_response(query: &str, limit: u32) -> Result<Vec<SymbolMatch>> {
    let matches = crate::adapters::alphavantage::quote::symbol_search(query).await?;
    Ok(matches
        .into_iter()
        .take(limit as usize)
        .map(to_symbol_match)
        .collect())
}

pub(crate) fn to_symbol_match_from_listing(dto: ListingEntryDTO) -> SymbolMatch {
    let active = dto
        .status
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("active"));
    init!(SymbolMatch {
        symbol: dto.symbol,
        id: None,
        name: dto.name,
        exchange: dto.exchange,
        asset_type: dto.asset_type,
        currency: None,
        active,
        market_cap_rank: None,
        thumbnail: None,
        image: None,
        ipo_date: dto.ipo_date.as_deref().and_then(parse_date),
        delisted_date: dto.delisting_date.as_deref().and_then(parse_date),
    })
}

/// Derive the distinct venue list from the listing-status universe.
///
/// Alpha Vantage has no exchange endpoint; the listed-security CSV is the only
/// place it names venues. Only `name` can be populated. The CSV carries no
/// MIC, locale, or venue type.
pub(crate) fn listings_to_exchanges(listings: Vec<ListingEntryDTO>) -> Vec<ExchangeInfo> {
    let names: BTreeSet<String> = listings
        .into_iter()
        .filter_map(|l| l.exchange)
        .filter(|e| !e.trim().is_empty())
        .collect();

    names
        .into_iter()
        .map(|name| {
            init!(ExchangeInfo {
                name: Some(name),
                ..Default::default()
            })
        })
        .collect()
}

/// Fetch the distinct exchanges represented in the active listing universe.
pub async fn fetch_exchanges_response() -> Result<Vec<ExchangeInfo>> {
    let listings =
        crate::adapters::alphavantage::fundamentals::listing_status(Some("active")).await?;
    Ok(listings_to_exchanges(listings))
}

/// Fetch the listed-security universe as symbol matches.
///
/// * `active`: `true` for currently listed securities, `false` for delisted.
pub async fn fetch_listing_status_response(active: bool) -> Result<Vec<SymbolMatch>> {
    let state = if active { "active" } else { "delisted" };
    let listings = crate::adapters::alphavantage::fundamentals::listing_status(Some(state)).await?;
    Ok(listings
        .into_iter()
        .map(to_symbol_match_from_listing)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(symbol: &str, exchange: Option<&str>, status: &str) -> ListingEntryDTO {
        serde_json::from_value(serde_json::json!({
            "symbol": symbol,
            "name": format!("{symbol} Inc"),
            "exchange": exchange,
            "asset_type": "Stock",
            "ipo_date": "1999-01-01",
            "delisting_date": null,
            "status": status
        }))
        .unwrap()
    }

    #[test]
    fn maps_a_search_hit_onto_the_neutral_model() {
        let dto: SymbolMatchDTO = serde_json::from_value(serde_json::json!({
            "symbol": "TSCO.LON",
            "name": "Tesco PLC",
            "asset_type": "Equity",
            "region": "United Kingdom",
            "market_open": "08:00",
            "market_close": "16:30",
            "timezone": "UTC+01",
            "currency": "GBX",
            "match_score": 0.7273
        }))
        .unwrap();

        let out = to_symbol_match(dto);
        assert_eq!(out.symbol, "TSCO.LON");
        assert_eq!(out.name.as_deref(), Some("Tesco PLC"));
        assert_eq!(out.exchange, None);
        assert_eq!(out.currency.as_deref(), Some("GBX"));
        assert_eq!(out.active, Some(true));
    }

    #[tokio::test]
    async fn search_leaves_the_region_out_of_exchange() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/query")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "SYMBOL_SEARCH".into()),
                mockito::Matcher::UrlEncoded("keywords".into(), "tesco".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{
                    "bestMatches": [
                        {
                            "1. symbol": "TSCO.LON",
                            "2. name": "Tesco PLC",
                            "3. type": "Equity",
                            "4. region": "United Kingdom",
                            "5. marketOpen": "08:00",
                            "6. marketClose": "16:30",
                            "7. timezone": "UTC+01",
                            "8. currency": "GBX",
                            "9. matchScore": "0.7273"
                        },
                        {
                            "1. symbol": "TSCDF",
                            "2. name": "Tesco plc",
                            "3. type": "Equity",
                            "4. region": "United States",
                            "5. marketOpen": "09:30",
                            "6. marketClose": "16:00",
                            "7. timezone": "UTC-04",
                            "8. currency": "USD",
                            "9. matchScore": "0.7143"
                        }
                    ]
                }"#,
            )
            .create_async()
            .await;

        let hits = crate::adapters::alphavantage::with_mock_server(
            &server.url(),
            fetch_symbol_search_response("tesco", 10),
        )
        .await
        .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].symbol, "TSCO.LON");
        assert_eq!(hits[1].currency.as_deref(), Some("USD"));
        assert!(hits.iter().all(|h| h.exchange.is_none()));
    }

    #[test]
    fn listing_status_maps_active_flag_case_insensitively() {
        assert_eq!(
            to_symbol_match_from_listing(listing("AAPL", Some("NASDAQ"), "Active")).active,
            Some(true)
        );
        assert_eq!(
            to_symbol_match_from_listing(listing("ENRN", Some("NYSE"), "delisted")).active,
            Some(false)
        );
    }

    #[test]
    fn exchanges_are_deduplicated_and_blank_entries_dropped() {
        let listings = vec![
            listing("AAPL", Some("NASDAQ"), "Active"),
            listing("MSFT", Some("NASDAQ"), "Active"),
            listing("IBM", Some("NYSE"), "Active"),
            listing("XXX", Some("  "), "Active"),
            listing("YYY", None, "Active"),
        ];

        let names: Vec<String> = listings_to_exchanges(listings)
            .into_iter()
            .filter_map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["NASDAQ".to_string(), "NYSE".to_string()]);
    }
}
