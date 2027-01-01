use std::sync::Arc;

use crate::cache::{self, Cache};
use finance_query::Providers;

use super::{ServiceError, ServiceResult};

fn quote_key(from: &str, to: &str) -> String {
    Cache::key(
        "forex-quote",
        &[&from.to_ascii_uppercase(), &to.to_ascii_uppercase()],
    )
}

/// A currency pair's current exchange rate, via `Capability::FOREX`.
pub async fn get_quote(
    cache: &Cache,
    providers: &Arc<Providers>,
    from: &str,
    to: &str,
) -> ServiceResult {
    let cache_key = quote_key(from, to);
    let providers = Arc::clone(providers);
    let from = from.to_string();
    let to = to.to_string();

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::QUOTES,
            cache::is_market_open(),
            || async move {
                let quote = providers.forex(&from, &to).quote().await?;
                serde_json::to_value(quote).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// Market-wide forex news via `Capability::FOREX` (FMP, then GDELT).
pub async fn get_news(cache: &Cache, providers: &Arc<Providers>, limit: u32) -> ServiceResult {
    let cache_key = Cache::key("forex_news", &[&limit.to_string()]);
    let providers = Arc::clone(providers);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::NEWS,
            cache::is_market_open(),
            || async move {
                // The pair is unused: this call routes on Capability::FOREX alone.
                let news = providers.market().forex_news(limit).await?;
                serde_json::to_value(&news).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_keys_fold_ascii_case_only() {
        assert_eq!(quote_key("eur", "usd"), quote_key("EUR", "USD"));
        assert_ne!(quote_key("eur", "u\u{17f}d"), quote_key("EUR", "USD"));
    }
}
