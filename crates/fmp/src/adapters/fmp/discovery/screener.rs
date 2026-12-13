//! Stock screener, symbol search, and CIK lookup endpoints for Financial Modeling Prep.

use finance_query_base::init;
use serde::{Deserialize, Serialize};

use finance_query_base::error::Result;

use crate::adapters::fmp::build_client;
use finance_query_base::models::discovery::reference::ScreenCriteria;

/// A result from the stock screener endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScreenerResultDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Company name.
    #[serde(rename = "companyName")]
    pub company_name: Option<String>,
    /// Market capitalization.
    #[serde(rename = "marketCap")]
    pub market_cap: Option<f64>,
    /// Sector.
    pub sector: Option<String>,
    /// Industry.
    pub industry: Option<String>,
    /// Beta.
    pub beta: Option<f64>,
    /// Current price.
    pub price: Option<f64>,
    /// Last annual dividend.
    #[serde(rename = "lastAnnualDividend")]
    pub last_annual_dividend: Option<f64>,
    /// Trading volume.
    pub volume: Option<f64>,
    /// Exchange.
    pub exchange: Option<String>,
    /// Short exchange name.
    #[serde(rename = "exchangeShortName")]
    pub exchange_short_name: Option<String>,
    /// Country.
    pub country: Option<String>,
    /// Whether the symbol is an ETF.
    #[serde(rename = "isEtf")]
    pub is_etf: Option<bool>,
    /// Whether the symbol is a fund.
    #[serde(rename = "isFund")]
    pub is_fund: Option<bool>,
    /// Whether the symbol is actively trading.
    #[serde(rename = "isActivelyTrading")]
    pub is_actively_trading: Option<bool>,
}

/// A result from the symbol search endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchResultDTO {
    /// Ticker symbol.
    pub symbol: Option<String>,
    /// Security name.
    pub name: Option<String>,
    /// Currency.
    pub currency: Option<String>,
    /// Full venue name (e.g. `"NASDAQ Global Select"`).
    #[serde(rename = "exchangeFullName")]
    pub exchange_full_name: Option<String>,
    /// Exchange code (e.g. `"NASDAQ"`).
    pub exchange: Option<String>,
}

/// Screen stocks by various financial criteria.
///
/// * `params` - Query params such as `marketCapMoreThan`, `sector`, `industry`, `country`, `exchange`, `limit`, etc.
pub async fn stock_screener(params: &[(&str, &str)]) -> Result<Vec<ScreenerResultDTO>> {
    let client = build_client()?;
    client.get("/stable/company-screener", params).await
}

/// Search for symbols matching a query string.
///
/// * `query` - Search query (e.g., `"apple"`)
/// * `limit` - Maximum number of results (optional)
/// * `exchange` - Filter by exchange (optional)
pub async fn symbol_search(
    query: &str,
    limit: Option<u32>,
    exchange: Option<&str>,
) -> Result<Vec<SearchResultDTO>> {
    let client = build_client()?;
    let limit_str = limit.map(|l| l.to_string());
    let mut params: Vec<(&str, &str)> = vec![("query", query)];
    if let Some(ref l) = limit_str {
        params.push(("limit", l));
    }
    if let Some(e) = exchange {
        params.push(("exchange", e));
    }
    client.get("/stable/search-symbol", &params).await
}

/// Search symbols and return provider-neutral matches.
pub async fn fetch_symbol_search_response(
    query: &str,
    limit: u32,
) -> Result<Vec<finance_query_base::models::discovery::reference::SymbolMatch>> {
    use finance_query_base::models::discovery::reference::SymbolMatch;
    let results = symbol_search(query, Some(limit), None).await?;
    Ok(results
        .into_iter()
        .filter_map(|r| {
            Some(init!(SymbolMatch {
                symbol: r.symbol?,
                id: None,
                name: r.name,
                // Prefer the short code (e.g. "NASDAQ") over the long venue name.
                exchange: r.exchange.or(r.exchange_full_name),
                asset_type: None,
                currency: r.currency,
                active: None,
                market_cap_rank: None,
                thumbnail: None,
                image: None,
                ipo_date: None,
                delisted_date: None,
            }))
        })
        .collect())
}

fn screener_query(filters: &ScreenCriteria) -> Vec<(&'static str, String)> {
    let mut q: Vec<(&'static str, String)> = Vec::new();
    let mut num = |k: &'static str, v: Option<f64>| {
        if let Some(v) = v {
            q.push((k, v.to_string()));
        }
    };
    num("marketCapMoreThan", filters.get_market_cap_min());
    num("marketCapLowerThan", filters.get_market_cap_max());
    num("priceMoreThan", filters.get_price_min());
    num("priceLowerThan", filters.get_price_max());
    num("volumeMoreThan", filters.get_volume_min());
    num("betaMoreThan", filters.get_beta_min());
    num("betaLowerThan", filters.get_beta_max());
    if let Some(sector) = filters.get_sector() {
        q.push(("sector", sector.display_name().to_string()));
    }
    for (k, v) in [
        ("industry", filters.get_industry()),
        ("exchange", filters.get_exchange()),
        ("country", filters.get_country()),
    ] {
        if let Some(v) = v {
            q.push((k, v.to_string()));
        }
    }
    if let Some(v) = filters.get_actively_trading() {
        q.push(("isActivelyTrading", v.to_string()));
    }
    if let Some(v) = filters.get_is_etf() {
        q.push(("isEtf", v.to_string()));
    }
    if let Some(v) = filters.get_is_fund() {
        q.push(("isFund", v.to_string()));
    }
    if let Some(v) = filters.get_limit() {
        q.push(("limit", v.to_string()));
    }
    q
}

/// Run a screener query and return provider-neutral matches.
pub async fn fetch_screener_response(
    filters: &finance_query_base::models::discovery::reference::ScreenCriteria,
) -> Result<finance_query_base::models::discovery::reference::ScreenResults> {
    use finance_query_base::models::discovery::reference::{ScreenMatch, ScreenResults};
    let owned = screener_query(filters);
    let params: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let results = stock_screener(&params).await?;
    let rows = results
        .into_iter()
        .filter_map(|r| {
            Some(init!(ScreenMatch {
                symbol: r.symbol?,
                name: r.company_name,
                price: r.price,
                market_cap: r.market_cap,
                sector: r.sector,
                industry: r.industry,
                beta: r.beta,
                volume: r.volume,
                exchange: r.exchange_short_name.or(r.exchange),
                country: r.country,
                is_etf: r.is_etf,
                is_actively_trading: r.is_actively_trading,
                is_fund: r.is_fund,
            }))
        })
        .collect();
    Ok(init!(ScreenResults {
        rows,
        total: None,
        offset: 0,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::Sector;

    #[tokio::test]
    async fn test_symbol_search_mock() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/search-symbol")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apikey".into(), "test-key".into()),
                mockito::Matcher::UrlEncoded("query".into(), "apple".into()),
                mockito::Matcher::UrlEncoded("limit".into(), "5".into()),
            ]))
            .with_status(200)
            .with_body(
                r#"[{
                    "symbol": "AAPL",
                    "name": "Apple Inc.",
                    "currency": "USD",
                    "exchangeFullName": "NASDAQ Global Select",
                    "exchange": "NASDAQ"
                }]"#,
            )
            .create_async()
            .await;

        let client = crate::adapters::fmp::build_test_client(&server.url()).unwrap();
        let result: Vec<SearchResultDTO> = client
            .get(
                "/stable/search-symbol",
                &[("query", "apple"), ("limit", "5")],
            )
            .await
            .unwrap();

        let hit = &result[0];
        assert_eq!(hit.symbol.as_deref(), Some("AAPL"));
        assert_eq!(hit.name.as_deref(), Some("Apple Inc."));
        assert_eq!(hit.currency.as_deref(), Some("USD"));
        assert_eq!(hit.exchange.as_deref(), Some("NASDAQ"));
        assert_eq!(
            hit.exchange_full_name.as_deref(),
            Some("NASDAQ Global Select")
        );
    }

    #[test]
    fn symbol_search_exposes_the_exchange_code() {
        let hits: Vec<SearchResultDTO> = serde_json::from_str(
            r#"[{"symbol":"AAPL","name":"Apple Inc.","currency":"USD",
                 "exchangeFullName":"NASDAQ Global Select","exchange":"NASDAQ"}]"#,
        )
        .unwrap();

        let matched: Vec<_> = hits
            .into_iter()
            .filter_map(|r| {
                Some(init!(
                    finance_query_base::models::discovery::reference::SymbolMatch {
                        symbol: r.symbol?,
                        id: None,
                        name: r.name,
                        exchange: r.exchange.or(r.exchange_full_name),
                        asset_type: None,
                        currency: r.currency,
                        active: None,
                        market_cap_rank: None,
                        thumbnail: None,
                        image: None,
                        ipo_date: None,
                        delisted_date: None,
                    }
                ))
            })
            .collect();

        assert_eq!(matched[0].exchange.as_deref(), Some("NASDAQ"));
    }

    #[test]
    fn empty_filters_render_no_query_params() {
        assert!(screener_query(&ScreenCriteria::new()).is_empty());
    }

    #[test]
    fn set_filters_render_with_provider_parameter_names() {
        let q = screener_query(
            &ScreenCriteria::new()
                .market_cap(Some(1e9), None)
                .price(None, Some(50.0))
                .sector(Sector::Technology)
                .actively_trading(true)
                .limit(25),
        );

        assert_eq!(
            q,
            vec![
                ("marketCapMoreThan", "1000000000".to_string()),
                ("priceLowerThan", "50".to_string()),
                ("sector", "Technology".to_string()),
                ("isActivelyTrading", "true".to_string()),
                ("limit", "25".to_string()),
            ]
        );
    }
}
