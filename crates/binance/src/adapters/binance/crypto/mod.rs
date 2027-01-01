//! `CRYPTO` capability for Binance public market data.

use finance_query_base::error::Result;
use finance_query_base::init;
use finance_query_base::models::crypto::CryptoQuote;
use finance_query_base::providers::{Operation, Provider};

use super::models::Ticker24hr;
use super::symbols;

/// Map a 24-hour ticker onto the canonical [`CryptoQuote`].
///
/// `market_cap` and `circulating_supply` stay `None`: an exchange knows what
/// trades on it, not how much of an asset exists. Route `CRYPTO` to CoinGecko
/// if you need supply-side figures.
pub(super) fn to_quote(id: &str, base_ticker: &str, ticker: Ticker24hr) -> CryptoQuote {
    let num = |s: &str| s.parse::<f64>().ok();

    init!(CryptoQuote {
        id: id.to_string(),
        symbol: base_ticker.to_string(),
        name: symbols::asset_name(base_ticker).map(str::to_string),
        price: num(&ticker.last_price),
        market_cap: None,
        volume_24h: num(&ticker.quote_volume),
        change: num(&ticker.price_change),
        change_percent: num(&ticker.price_change_percent),
        high_24h: num(&ticker.high_price),
        low_24h: num(&ticker.low_price),
        circulating_supply: None,
    })
}

/// Fetch a Binance spot quote for `id` priced in `vs_currency`.
///
/// An id that maps to no ticker reports `NotSupported`, so dispatch tries the
/// next provider.
pub(crate) async fn fetch_crypto_quote_response(
    id: &str,
    vs_currency: &str,
) -> Result<CryptoQuote> {
    let (Some(base), Some(market)) = (symbols::resolve_ticker(id), symbols::pair(id, vs_currency))
    else {
        return Err(Operation::CryptoQuote.not_supported(Provider::Binance));
    };
    let ticker = super::client()?.ticker_24hr(&market).await?;
    Ok(to_quote(id, &base, ticker))
}
