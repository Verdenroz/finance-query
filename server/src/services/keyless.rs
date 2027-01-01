//! Keyless provider services: GDELT global news search and CFTC Commitments
//! of Traders. Both call the library's keyless shortcut modules directly:
//! neither needs an API key or provider routing.

use finance_query::ticker_key;
use std::sync::Arc;

use crate::cache::{self, Cache};
use finance_query::{NaiveDate, Providers};

use super::{ServiceError, ServiceResult};

/// Worldwide news mentioning `symbol`, from GDELT DOC 2.0.
///
/// GDELT self-paces to ~1 request per 5 seconds process-wide, so this is
/// cached aggressively: an uncached burst would serialise behind that
/// limiter.
pub async fn get_gdelt_news(cache: &Cache, symbol: &str) -> ServiceResult {
    let cache_key = Cache::key("gdelt_news", &[symbol]);
    let sym = symbol.to_string();

    cache
        .get_or_fetch(&cache_key, cache::ttl::GENERAL_NEWS, false, || async move {
            let news = finance_query::gdelt::news(&sym).await?;
            serde_json::to_value(&news).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

/// Weekly CFTC Commitments of Traders positioning for a futures contract.
///
/// Reports publish weekly, so the response is cached for a long interval.
pub async fn get_commitments_of_traders(
    cache: &Cache,
    symbol: &str,
    range: Option<(NaiveDate, NaiveDate)>,
) -> ServiceResult {
    let (from, to) = range.map_or_else(Default::default, |(from, to)| {
        (from.to_string(), to.to_string())
    });
    let cache_key = Cache::key("cftc_cot", &[symbol, &from, &to]);
    let sym = symbol.to_string();

    cache
        .get_or_fetch(&cache_key, cache::ttl::FINANCIALS, false, || async move {
            let cot = finance_query::cftc::commitments_of_traders(&sym, range).await?;
            serde_json::to_value(&cot).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

/// How long symbol details stay cached. A result without a CIK may lack it
/// only because EDGAR was unreachable, so it is refetched sooner.
fn details_ttl(details: &serde_json::Value) -> cache::CacheTtl {
    match details.get("cik") {
        Some(serde_json::Value::Null) | None => cache::ttl::INCOMPLETE_METADATA,
        Some(_) => cache::ttl::METADATA,
    }
}

/// Reference detail for one symbol, provider-routed (Capability::DISCOVERY).
pub async fn get_symbol_details(
    cache: &Cache,
    providers: &Arc<Providers>,
    symbol: &str,
) -> ServiceResult {
    let cache_key = Cache::key("symbol_details", &[&*ticker_key(symbol)]);
    let providers = Arc::clone(providers);
    let symbol = symbol.to_string();
    cache
        .get_or_fetch_with(
            &cache_key,
            false,
            |details| Some(details_ttl(details)),
            || async move {
                let details = providers.discovery().details(&symbol).await?;
                serde_json::to_value(&details).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// Listed or delisted symbols, provider-routed (Capability::DISCOVERY).
pub async fn get_listing_status(
    cache: &Cache,
    providers: &Arc<Providers>,
    active: bool,
) -> ServiceResult {
    let cache_key = Cache::key("listing_status", &[&active.to_string()]);
    let providers = Arc::clone(providers);
    cache
        .get_or_fetch(&cache_key, cache::ttl::METADATA, false, || async move {
            let status = if active {
                finance_query::ListingStatus::Active
            } else {
                finance_query::ListingStatus::Delisted
            };
            let symbols = providers.discovery().listing_status(status).await?;
            serde_json::to_value(&symbols).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_without_a_cik_are_cached_briefly() {
        let without = serde_json::json!({ "symbol": "AAPL", "cik": null });
        let with = serde_json::json!({ "symbol": "AAPL", "cik": 320193 });
        assert_eq!(
            details_ttl(&without).get(false),
            cache::ttl::INCOMPLETE_METADATA.get(false)
        );
        assert_eq!(
            details_ttl(&with).get(false),
            cache::ttl::METADATA.get(false)
        );
    }
}
