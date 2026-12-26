//! CoinGecko data models.
//!
//! Re-exports canonical type from `finance_query_base::models::crypto`.

use std::collections::HashMap;

use serde::Deserialize;

use finance_query_base::init;
use finance_query_base::models::crypto::CoinQuote;

// ============================================================================
// Markets (`/coins/markets`)
// ============================================================================

/// One coin from `/coins/markets`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CoinQuoteDTO {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub current_price: Option<f64>,
    pub market_cap: Option<f64>,
    pub price_change_percentage_24h: Option<f64>,
    pub price_change_24h: Option<f64>,
    pub high_24h: Option<f64>,
    pub low_24h: Option<f64>,
    pub total_volume: Option<f64>,
    pub circulating_supply: Option<f64>,
    pub image: Option<String>,
    pub market_cap_rank: Option<u32>,
}

impl From<CoinQuoteDTO> for CoinQuote {
    fn from(d: CoinQuoteDTO) -> Self {
        init!(CoinQuote {
            id: d.id,
            symbol: d.symbol.to_ascii_uppercase(),
            name: d.name,
            price: d.current_price,
            market_cap: d.market_cap,
            change_percent_24h: d.price_change_percentage_24h,
            volume_24h: d.total_volume,
            circulating_supply: d.circulating_supply,
            image: d.image,
            market_cap_rank: d.market_cap_rank,
        })
    }
}

// ============================================================================
// Errors
// ============================================================================

/// CoinGecko's error body: `{"error": {"status": {"error_code": ..}}}`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ErrorResponseDTO {
    pub error: ErrorDTO,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ErrorDTO {
    pub status: ErrorStatusDTO,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ErrorStatusDTO {
    pub error_code: u32,
}

// ============================================================================
// Search (`/search`)
// ============================================================================

/// Raw `/search` response.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SearchResponseDTO {
    #[serde(default)]
    pub coins: Vec<SearchCoinDTO>,
}

/// One coin match from `/search`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SearchCoinDTO {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub market_cap_rank: Option<u32>,
    /// Small (~25px) icon.
    #[serde(default)]
    pub thumb: Option<String>,
    /// Full-size logo.
    #[serde(default)]
    pub large: Option<String>,
}

// ============================================================================
// Trending (`/search/trending`)
// ============================================================================

/// Raw `/search/trending` response.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TrendingResponseDTO {
    #[serde(default)]
    pub coins: Vec<TrendingCoinWrapperDTO>,
}

/// A trending entry wraps its coin data under `"item"`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TrendingCoinWrapperDTO {
    pub item: TrendingCoinItemDTO,
}

/// One coin's data within a trending entry.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TrendingCoinItemDTO {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub market_cap_rank: Option<u32>,
    pub price_btc: Option<f64>,
    pub score: Option<u32>,
}

// ============================================================================
// Global (`/global`)
// ============================================================================

/// Raw `/global` response.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GlobalResponseDTO {
    pub data: GlobalDataDTO,
}

/// The `"data"` payload of `/global`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GlobalDataDTO {
    pub active_cryptocurrencies: Option<u32>,
    pub markets: Option<u32>,
    #[serde(default)]
    pub total_market_cap: HashMap<String, f64>,
    #[serde(default)]
    pub total_volume: HashMap<String, f64>,
    #[serde(default)]
    pub market_cap_percentage: HashMap<String, f64>,
    pub market_cap_change_percentage_24h_usd: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn market_rows_carry_uppercase_tickers() {
        let rows: Vec<CoinQuoteDTO> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/coingecko/markets.json"
        ))
        .unwrap();
        let quotes: Vec<CoinQuote> = rows.into_iter().map(CoinQuote::from).collect();
        assert_eq!(quotes[0].id, "bitcoin");
        assert_eq!(quotes[0].symbol, "BTC");
        assert_eq!(quotes[1].id, "avalanche-2");
        assert_eq!(quotes[1].symbol, "AVAX");
    }
}
