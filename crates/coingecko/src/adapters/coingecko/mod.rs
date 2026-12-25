//! CoinGecko cryptocurrency data.
//!
//! Requires the `coingecko` feature flag.
//!
//! Uses the CoinGecko public API (no key required, 30 req/min free tier).
//! Rate limiting is handled automatically via a process-global client.
//!
//! # Quick Start
//!
//! ```text
//! use finance_query::coingecko;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Top 10 coins by market cap in USD
//! let top = coingecko::coins("usd", 10).await?;
//! for coin in &top {
//!     println!("{}: ${:.2}", coin.symbol, coin.price.unwrap_or(0.0));
//! }
//!
//! // Single coin by CoinGecko ID
//! let btc = coingecko::coin("bitcoin", "usd").await?;
//! println!("BTC: ${:.2}", btc.price.unwrap_or(0.0));
//! # Ok(())
//! # }
//! ```

pub(crate) mod chart; // CHART
mod client;
pub(crate) mod discovery; // DISCOVERY
mod models;

use client::CoinGeckoClient;
use finance_query_base::init;
use std::borrow::Cow;
use std::sync::OnceLock;

use finance_query_base::support::singleton::keyless_limiter;

pub use discovery::fetch_symbol_search_response;
use finance_query_base::error::Result;
pub use finance_query_base::models::crypto::CoinQuote;

/// Process-global CoinGecko client (initialized lazily on first use).
static COINGECKO_CLIENT: OnceLock<CoinGeckoClient> = OnceLock::new();

keyless_limiter!(rate = client::COINGECKO_RATE_PER_SEC);

/// The shared client, or a fresh one against the scoped endpoint. The scoped
/// client is not cached: each `Providers` owns its own origin.
fn client() -> Result<Cow<'static, CoinGeckoClient>> {
    if let Some(origin) = finance_query_base::support::keys::scoped_key("coingecko")
        .and_then(|scoped| scoped.base_url)
    {
        return Ok(Cow::Owned(CoinGeckoClient::new(&origin, shared_limiter())?));
    }
    if COINGECKO_CLIENT.get().is_none() {
        let _ = COINGECKO_CLIENT.set(CoinGeckoClient::new(
            client::COINGECKO_ORIGIN,
            shared_limiter(),
        )?);
    }
    Ok(Cow::Borrowed(
        COINGECKO_CLIENT.get().expect("just set above"),
    ))
}

/// Fetch the top `limit` cryptocurrencies by market cap.
///
/// # Arguments
///
/// * `vs_currency` - Quote currency (e.g., `"usd"`, `"eur"`, `"btc"`)
/// * `limit` - Number of coins to return, 1 to 250
///
/// # Errors
///
/// Returns [`FinanceError::InvalidParameter`](finance_query_base::error::FinanceError::InvalidParameter)
/// when `limit` is 0 or above 250, and an error on network failure or if the
/// CoinGecko API rate limit is exceeded.
pub async fn coins(vs_currency: &str, limit: u32) -> Result<Vec<CoinQuote>> {
    attributed(async { client()?.coins(vs_currency, limit).await }).await
}

/// Fetch a single coin by its CoinGecko ID (e.g., `"bitcoin"`, `"ethereum"`).
///
/// Use <https://api.coingecko.com/api/v3/coins/list> to discover CoinGecko IDs.
///
/// # Arguments
///
/// * `id` - CoinGecko coin ID
/// * `vs_currency` - Quote currency (e.g., `"usd"`)
pub async fn coin(id: &str, vs_currency: &str) -> Result<CoinQuote> {
    attributed(async { client()?.coin(id, vs_currency).await }).await
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical CryptoQuote for a CoinGecko coin.
pub async fn fetch_crypto_quote_response(
    id: &str,
    vs_currency: &str,
) -> Result<finance_query_base::models::crypto::CryptoQuote> {
    let market = attributed(async { client()?.coin_market(id, vs_currency).await }).await?;
    Ok(to_crypto_quote(market))
}

fn to_crypto_quote(d: models::CoinQuoteDTO) -> finance_query_base::models::crypto::CryptoQuote {
    init!(finance_query_base::models::crypto::CryptoQuote {
        id: d.id,
        symbol: d.symbol.to_ascii_uppercase(),
        name: Some(d.name),
        price: d.current_price,
        market_cap: d.market_cap,
        volume_24h: d.total_volume,
        change: d.price_change_24h,
        change_percent: d.price_change_percentage_24h,
        high_24h: d.high_24h,
        low_24h: d.low_24h,
        circulating_supply: d.circulating_supply,
    })
}

/// Convert one trending-coin wrapper into the canonical [`TrendingCoin`](finance_query_base::models::crypto::TrendingCoin).
fn to_trending_coin(
    w: models::TrendingCoinWrapperDTO,
) -> finance_query_base::models::crypto::TrendingCoin {
    init!(finance_query_base::models::crypto::TrendingCoin {
        id: Some(w.item.id),
        symbol: Some(w.item.symbol.to_ascii_uppercase()),
        name: Some(w.item.name),
        market_cap_rank: w.item.market_cap_rank,
        price_btc: w.item.price_btc,
        score: w.item.score,
    })
}

/// Fetch coins trending in the last 24h as canonical [`TrendingCoin`](finance_query_base::models::crypto::TrendingCoin)s.
pub async fn fetch_crypto_trending_response()
-> Result<Vec<finance_query_base::models::crypto::TrendingCoin>> {
    attributed(async {
        let resp = client()?.trending().await?;
        Ok(resp.coins.into_iter().map(to_trending_coin).collect())
    })
    .await
}

/// Convert the raw `/global` payload into canonical [`GlobalCryptoStats`](finance_query_base::models::crypto::GlobalCryptoStats).
fn to_global_crypto_stats(
    data: models::GlobalDataDTO,
) -> finance_query_base::models::crypto::GlobalCryptoStats {
    init!(finance_query_base::models::crypto::GlobalCryptoStats {
        active_cryptocurrencies: data.active_cryptocurrencies,
        markets: data.markets,
        total_market_cap_usd: data.total_market_cap.get("usd").copied(),
        total_volume_usd: data.total_volume.get("usd").copied(),
        btc_dominance: data.market_cap_percentage.get("btc").copied(),
        eth_dominance: data.market_cap_percentage.get("eth").copied(),
        market_cap_change_percent_24h_usd: data.market_cap_change_percentage_24h_usd,
    })
}

/// Fetch aggregate global cryptocurrency market statistics.
pub async fn fetch_crypto_global_response()
-> Result<finance_query_base::models::crypto::GlobalCryptoStats> {
    attributed(async {
        let resp = client()?.global().await?;
        Ok(to_global_crypto_stats(resp.data))
    })
    .await
}

async fn attributed<T>(call: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    call.await
        .map_err(|error| error.with_provider(finance_query_base::Provider::CoinGecko))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crypto_quote_keeps_the_24h_change_and_range() {
        let market: models::CoinQuoteDTO = serde_json::from_value(serde_json::json!({
            "id": "bitcoin",
            "symbol": "btc",
            "name": "Bitcoin",
            "current_price": 97000.0,
            "price_change_24h": -1200.5,
            "price_change_percentage_24h": -1.22,
            "high_24h": 98500.0,
            "low_24h": 96100.0
        }))
        .unwrap();
        let quote = to_crypto_quote(market);
        assert_eq!(quote.symbol, "BTC");
        assert_eq!(quote.change, Some(-1200.5));
        assert_eq!(quote.high_24h, Some(98500.0));
        assert_eq!(quote.low_24h, Some(96100.0));
    }

    #[tokio::test]
    async fn a_failed_request_names_coingecko() {
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            String::new(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some("http://127.0.0.1:1".into());
        let keys = std::sync::Arc::new([("coingecko", key)].into_iter().collect());
        let error = finance_query_base::support::keys::scope(keys, coins("usd", 10))
            .await
            .unwrap_err();
        assert_eq!(
            error.provider(),
            Some(finance_query_base::Provider::CoinGecko)
        );
    }

    #[test]
    fn maps_trending_wrapper_and_uppercases_symbol() {
        let dto: models::TrendingResponseDTO = serde_json::from_value(serde_json::json!({
            "coins": [{
                "item": {
                    "id": "bitcoin",
                    "name": "Bitcoin",
                    "symbol": "btc",
                    "market_cap_rank": 1,
                    "price_btc": 1.0,
                    "score": 0
                }
            }]
        }))
        .unwrap();

        let coins: Vec<_> = dto.coins.into_iter().map(to_trending_coin).collect();
        assert_eq!(coins.len(), 1);
        assert_eq!(coins[0].id.as_deref(), Some("bitcoin"));
        assert_eq!(coins[0].symbol.as_deref(), Some("BTC"));
        assert_eq!(coins[0].market_cap_rank, Some(1));
        assert_eq!(coins[0].score, Some(0));
    }

    #[test]
    fn maps_global_stats_extracting_usd_and_dominance() {
        let dto: models::GlobalResponseDTO = serde_json::from_value(serde_json::json!({
            "data": {
                "active_cryptocurrencies": 18137,
                "markets": 1510,
                "total_market_cap": { "usd": 3_000_000_000_000.0_f64, "btc": 30_000_000.0_f64 },
                "total_volume": { "usd": 100_000_000_000.0_f64 },
                "market_cap_percentage": { "btc": 45.2, "eth": 18.1 },
                "market_cap_change_percentage_24h_usd": 0.64
            }
        }))
        .unwrap();

        let stats = to_global_crypto_stats(dto.data);
        assert_eq!(stats.active_cryptocurrencies, Some(18137));
        assert_eq!(stats.total_market_cap_usd, Some(3_000_000_000_000.0));
        assert_eq!(stats.total_volume_usd, Some(100_000_000_000.0));
        assert_eq!(stats.btc_dominance, Some(45.2));
        assert_eq!(stats.eth_dominance, Some(18.1));
        assert_eq!(stats.market_cap_change_percent_24h_usd, Some(0.64));
    }

    #[test]
    fn global_stats_missing_currency_key_yields_none() {
        let dto: models::GlobalResponseDTO = serde_json::from_value(serde_json::json!({
            "data": {
                "active_cryptocurrencies": null,
                "markets": null,
                "total_market_cap": {},
                "total_volume": {},
                "market_cap_percentage": {},
                "market_cap_change_percentage_24h_usd": null
            }
        }))
        .unwrap();

        let stats = to_global_crypto_stats(dto.data);
        assert_eq!(stats.total_market_cap_usd, None);
        assert_eq!(stats.btc_dominance, None);
    }
}
