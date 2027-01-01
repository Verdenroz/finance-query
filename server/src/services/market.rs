use finance_query::ticker_key;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cache::{self, Cache};
use finance_query::{
    IndicesRegion, Providers, Region, Screener, ScreenerOptions, Tickers, finance,
};
use tracing::info;

use super::{ServiceError, ServiceResult, enrichment_complete, lang_key};

pub async fn get_trending(cache: &Cache, region: Option<Region>) -> ServiceResult {
    let region_str = region
        .map(|r| format!("{:?}", r))
        .unwrap_or_else(|| "US".to_string());
    let cache_key = Cache::key("trending", &[&region_str]);

    let complete = AtomicBool::new(true);
    let complete = &complete;
    cache
        .get_or_fetch_complete(
            &cache_key,
            cache::ttl::MOVERS,
            cache::is_market_open(),
            |_| complete.load(Ordering::Relaxed),
            || async move {
                let trending = finance::trending(region).await?;
                // Yahoo's trending endpoint only returns bare symbols: enrich
                // each with a batch quote lookup so name/price/change aren't null.
                let symbols: Vec<&str> = trending.iter().map(|t| t.symbol.as_str()).collect();
                let quotes = if symbols.is_empty() {
                    finance_query::SymbolMap::new()
                } else {
                    let response = Tickers::builder(symbols).build().await?.quotes().await?;
                    complete.store(enrichment_complete(response.errors.values()), Ordering::Relaxed);
                    response.quotes
                };
                let enriched: Vec<serde_json::Value> = trending
                    .into_iter()
                    .map(|t| {
                        let quote_json = quotes
                            .get(&t.symbol)
                            .and_then(|q| serde_json::to_value(q).ok());
                        serde_json::json!({
                            "symbol": t.symbol,
                            "shortName": quote_json.as_ref().and_then(|v| v.get("shortName")).cloned(),
                            "regularMarketPrice": quote_json.as_ref().and_then(|v| v.get("regularMarketPrice")).cloned(),
                            "regularMarketChangePercent": quote_json.as_ref().and_then(|v| v.get("regularMarketChangePercent")).cloned(),
                        })
                    })
                    .collect();
                serde_json::to_value(enriched).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_indices(cache: &Cache, region: Option<IndicesRegion>) -> ServiceResult {
    let region_str = region.map(|r| r.as_str()).unwrap_or("all");
    let cache_key = Cache::key("indices", &[region_str]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::INDICES,
            cache::is_market_open(),
            || async move {
                let batch_response = finance::indices(region).await?;
                info!(
                    "Indices fetch complete: {} success, {} errors",
                    batch_response.success_count(),
                    batch_response.error_count()
                );
                serde_json::to_value(&batch_response).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_fear_and_greed(cache: &Cache) -> ServiceResult {
    let cache_key = Cache::key("fear_and_greed", &[]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::GENERAL_NEWS,
            cache::is_market_open(),
            || async {
                let fng = finance::fear_and_greed().await?;
                serde_json::to_value(&fng).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_market_summary(
    cache: &Cache,
    region: Option<Region>,
    lang: Option<&str>,
) -> ServiceResult {
    let region_str = region
        .map(|r| format!("{:?}", r))
        .unwrap_or_else(|| "US".to_string());
    let cache_key = Cache::key("market_summary", &[&region_str, lang_key(lang)]);
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::INDICES,
            cache::is_market_open(),
            || async move {
                let mut summary = finance::market_summary(region).await?;
                super::translate(&mut summary, lang.as_deref()).await?;
                serde_json::to_value(summary).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_screener(
    cache: &Cache,
    screener: Screener,
    options: ScreenerOptions,
) -> ServiceResult {
    let cache_key = Cache::key(
        "screener",
        &[
            screener.as_str(),
            &options.get_count().to_string(),
            &options.get_offset().to_string(),
        ],
    );

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::MOVERS,
            cache::is_market_open(),
            || async move {
                let data = finance::screener(screener, &options).await?;
                serde_json::to_value(data).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_sector(
    cache: &Cache,
    sector: finance_query::Sector,
    sector_str: &str,
    lang: Option<&str>,
) -> ServiceResult {
    let cache_key = Cache::key("sector", &[sector_str, lang_key(lang)]);
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::SECTORS,
            cache::is_market_open(),
            || async move {
                let mut data = finance::sector(sector).await?;
                super::translate(&mut data, lang.as_deref()).await?;
                serde_json::to_value(data).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_industry(
    cache: &Cache,
    industry: finance_query::Industry,
    lang: Option<&str>,
) -> ServiceResult {
    let cache_key = Cache::key("industry", &[industry.as_slug(), lang_key(lang)]);
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::SECTORS,
            cache::is_market_open(),
            || async move {
                let mut data = finance::industry(industry).await?;
                super::translate(&mut data, lang.as_deref()).await?;
                serde_json::to_value(data).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// How long a per-sector list stays cached. A list missing a sector may have
/// lost it to a refused or failed fetch, so it is refetched sooner. Providers
/// may list a sector once per exchange, so sectors are counted by name.
fn sectors_ttl(sectors: &serde_json::Value) -> cache::CacheTtl {
    let Some(list) = sectors.as_array() else {
        return cache::ttl::SECTORS;
    };
    let named: std::collections::HashSet<&str> = list
        .iter()
        .filter_map(|row| row.get("sector")?.as_str())
        .collect();
    if named.len() < finance_query::Sector::all().len() {
        brief_ttl(cache::ttl::SECTORS)
    } else {
        cache::ttl::SECTORS
    }
}

fn brief_ttl(full: cache::CacheTtl) -> cache::CacheTtl {
    full.at_most(cache::ttl::INCOMPLETE_SECTORS_MAX)
}

/// Aggregate performance for every sector, via `Capability::MARKET`
/// (Yahoo screener fan-out, keyless).
pub async fn get_sector_performance(cache: &Cache, providers: &Arc<Providers>) -> ServiceResult {
    let cache_key = Cache::key("market-sector-performance", &[]);
    let providers = Arc::clone(providers);

    cache
        .get_or_fetch_with(
            &cache_key,
            cache::is_market_open(),
            |sectors| Some(sectors_ttl(sectors)),
            || async move {
                let data = providers.market().sector_performance().await?;
                serde_json::to_value(data).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// Price/earnings ratios by sector, via `Capability::MARKET` (Yahoo screener
/// fan-out, keyless).
pub async fn get_sector_pe(cache: &Cache, providers: &Arc<Providers>) -> ServiceResult {
    let cache_key = Cache::key("market-sector-pe", &[]);
    let providers = Arc::clone(providers);

    cache
        .get_or_fetch_with(
            &cache_key,
            cache::is_market_open(),
            |sectors| Some(sectors_ttl(sectors)),
            || async move {
                let data = providers.market().sector_pe().await?;
                serde_json::to_value(data).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// Additions and removals from an index's constituent list.
pub async fn get_index_constituent_changes(
    cache: &Cache,
    providers: &Arc<Providers>,
    symbol: &str,
) -> ServiceResult {
    let cache_key = Cache::key("index_constituent_changes", &[&*ticker_key(symbol)]);
    let providers = Arc::clone(providers);
    let symbol = symbol.to_string();
    cache
        .get_or_fetch(&cache_key, cache::ttl::METADATA, false, || async move {
            let changes = providers.index(&symbol).constituent_changes().await?;
            serde_json::to_value(&changes).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

/// Sector performance for the last `limit` sessions.
pub async fn get_sector_performance_history(
    cache: &Cache,
    providers: &Arc<Providers>,
    limit: u32,
) -> ServiceResult {
    let cache_key = Cache::key("sector_performance_history", &[&limit.to_string()]);
    let providers = Arc::clone(providers);
    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::SECTORS,
            cache::is_market_open(),
            || async move {
                let history = providers.market().sector_performance_history(limit).await?;
                serde_json::to_value(&history).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::{
        Capability, MarketProvider, MoverDirection, MoverQuote, Provider, ProviderAdapter,
        ProviderCore, Sector, SectorPe, SectorPerformance,
    };

    struct Sectors {
        names: usize,
        exchanges: usize,
    }

    impl Sectors {
        fn rows<T>(&self, row: impl Fn(&str) -> T) -> Vec<T> {
            Sector::all()[..self.names]
                .iter()
                .flat_map(|sector| (0..self.exchanges).map(move |_| sector.display_name()))
                .map(row)
                .collect()
        }
    }

    impl ProviderCore for Sectors {
        fn id(&self) -> Provider {
            Provider::custom("sectors")
        }
    }

    #[finance_query::async_trait]
    impl MarketProvider for Sectors {
        async fn fetch_market_movers(
            &self,
            _: MoverDirection,
        ) -> finance_query::Result<Vec<MoverQuote>> {
            Ok(Vec::new())
        }

        async fn fetch_sector_performance(&self) -> finance_query::Result<Vec<SectorPerformance>> {
            Ok(self.rows(|name| {
                let mut row = SectorPerformance::default();
                row.sector = name.to_string();
                row
            }))
        }

        async fn fetch_sector_pe(&self) -> finance_query::Result<Vec<SectorPe>> {
            Ok(self.rows(|name| {
                let mut row = SectorPe::default();
                row.sector = name.to_string();
                row
            }))
        }
    }

    impl ProviderAdapter for Sectors {
        fn as_market(&self) -> Option<&dyn MarketProvider> {
            Some(self)
        }
    }

    async fn ttls_for(names: usize, exchanges: usize) -> [cache::CacheTtl; 2] {
        let providers = Arc::new(
            Providers::builder()
                .providers([])
                .with_adapter(Arc::new(Sectors { names, exchanges }))
                .route(Capability::MARKET, [Provider::custom("sectors")])
                .build()
                .await
                .unwrap(),
        );
        let cache = Cache::new(None).await;
        let performance = get_sector_performance(&cache, &providers).await.unwrap();
        let pe = get_sector_pe(&cache, &providers).await.unwrap();
        [sectors_ttl(&performance), sectors_ttl(&pe)]
    }

    fn seconds(ttl: cache::CacheTtl) -> (u64, u64) {
        (ttl.get(true), ttl.get(false))
    }

    #[tokio::test]
    async fn every_sector_keeps_the_sector_ttl() {
        for ttl in ttls_for(Sector::all().len(), 1).await {
            assert_eq!(seconds(ttl), seconds(cache::ttl::SECTORS));
        }
    }

    #[tokio::test]
    async fn rows_per_exchange_count_each_sector_once() {
        for ttl in ttls_for(Sector::all().len(), 2).await {
            assert_eq!(seconds(ttl), seconds(cache::ttl::SECTORS));
        }
        for ttl in ttls_for(Sector::all().len() - 1, 2).await {
            assert_eq!(seconds(ttl), (120, 120));
        }
    }

    #[tokio::test]
    async fn a_missing_sector_is_cached_briefly() {
        for ttl in ttls_for(Sector::all().len() - 1, 1).await {
            assert_eq!(seconds(ttl), (120, 120));
        }
    }

    #[test]
    fn the_brief_ttl_never_outlasts_the_sector_ttl() {
        for full in [cache::ttl::SECTORS, cache::CacheTtl::new(30, 90)] {
            let brief = brief_ttl(full);
            for open in [true, false] {
                assert_eq!(brief.get(open), full.get(open).min(120), "open: {open}");
            }
        }
    }
}
