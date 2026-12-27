//! US Treasury securities auction services, provider-routed through
//! `Capability::ECONOMIC` (TreasuryDirect, under `Provider::FiscalData`, serves them).

use std::sync::Arc;

use crate::cache::{self, Cache};
use finance_query::{Providers, TreasuryAuctionQuery};

use super::{ServiceError, ServiceResult};

fn auctions_key(query: &TreasuryAuctionQuery) -> String {
    let mut security_types: Vec<&str> = query.security_types.iter().map(|t| t.as_str()).collect();
    security_types.sort_unstable();
    Cache::key(
        "treasury_auctions_v2",
        &[
            &security_types.join(","),
            query.security_term.as_deref().unwrap_or(""),
            &query.from.map(|d| d.to_string()).unwrap_or_default(),
            &query.to.map(|d| d.to_string()).unwrap_or_default(),
            &query.limit.map(|l| l.to_string()).unwrap_or_default(),
        ],
    )
}

/// Auctions matching `query`, most recent auction date first.
pub async fn get_treasury_auctions(
    cache: &Cache,
    providers: &Arc<Providers>,
    query: TreasuryAuctionQuery,
) -> ServiceResult {
    let cache_key = auctions_key(&query);
    let providers = Arc::clone(providers);
    cache
        .get_or_fetch(&cache_key, cache::ttl::ANALYSIS, false, || async move {
            let auctions = providers
                .economic_catalog()
                .treasury_auctions(&query)
                .await?;
            serde_json::to_value(&auctions).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

/// Auctions Treasury has scheduled but not yet held, soonest first.
pub async fn get_upcoming_auctions(cache: &Cache, providers: &Arc<Providers>) -> ServiceResult {
    let cache_key = Cache::key("upcoming_auctions_v2", &[]);
    let providers = Arc::clone(providers);
    cache
        .get_or_fetch(&cache_key, cache::ttl::ANALYSIS, false, || async move {
            let upcoming = providers.economic_catalog().upcoming_auctions().await?;
            serde_json::to_value(&upcoming).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::TreasurySecurityType;

    #[test]
    fn auction_keys_ignore_security_type_order() {
        let query = |types: [TreasurySecurityType; 2]| {
            auctions_key(&TreasuryAuctionQuery::new().security_types(types))
        };
        assert_eq!(
            query([TreasurySecurityType::Bill, TreasurySecurityType::Note]),
            query([TreasurySecurityType::Note, TreasurySecurityType::Bill])
        );
    }
}
