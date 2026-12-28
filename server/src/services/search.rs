use std::sync::atomic::{AtomicBool, Ordering};

use crate::cache::{self, Cache};
use finance_query::{Region, Tickers, finance};

use super::{ServiceError, ServiceResult, enrichment_complete, lang_key};

/// Boolean feature flags for a search request.
#[derive(Clone, Copy, Default)]
pub struct SearchFlags {
    pub fuzzy: bool,
    pub logo: bool,
    pub research: bool,
    pub cultural: bool,
}

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

fn search_key(
    query: &str,
    quotes: u32,
    news: u32,
    flags: SearchFlags,
    region: Option<Region>,
    lang: Option<&str>,
) -> String {
    Cache::key(
        "search",
        &[
            &query.to_lowercase(),
            &quotes.to_string(),
            &news.to_string(),
            flag(flags.fuzzy),
            flag(flags.logo),
            flag(flags.research),
            flag(flags.cultural),
            region.map_or("", |r| r.region()),
            lang_key(lang),
        ],
    )
}

pub async fn search(
    cache: &Cache,
    query: &str,
    quotes: u32,
    news: u32,
    flags: SearchFlags,
    region: Option<Region>,
    lang: Option<&str>,
) -> ServiceResult {
    let cache_key = search_key(query, quotes, news, flags, region, lang);
    let query = query.to_string();
    let lang = lang.map(str::to_string);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::SEARCH,
            cache::is_market_open(),
            || async move {
                let mut options = finance_query::SearchOptions::new()
                    .quotes_count(quotes)
                    .news_count(news)
                    .enable_fuzzy_query(flags.fuzzy)
                    .enable_logo_url(flags.logo)
                    .enable_research_reports(flags.research)
                    .enable_cultural_assets(flags.cultural);

                if let Some(r) = region {
                    options = options.region(r);
                }

                let mut result = finance::search(&query, &options).await?;
                super::translate(&mut result, lang.as_deref()).await?;
                serde_json::to_value(&result).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

fn lookup_key(
    query: &str,
    lookup_type: finance_query::LookupType,
    count: u32,
    logo: bool,
    region: Option<Region>,
    lang: Option<&str>,
) -> String {
    Cache::key(
        "lookup",
        &[
            &query.to_lowercase(),
            &format!("{lookup_type:?}").to_lowercase(),
            &count.to_string(),
            flag(logo),
            region.map_or("", |r| r.region()),
            lang_key(lang),
        ],
    )
}

pub async fn lookup(
    cache: &Cache,
    query: &str,
    lookup_type: finance_query::LookupType,
    count: u32,
    logo: bool,
    region: Option<Region>,
    lang: Option<&str>,
) -> ServiceResult {
    let cache_key = lookup_key(query, lookup_type, count, logo, region, lang);
    let query = query.to_string();
    let lang = lang.map(str::to_string);
    let complete = AtomicBool::new(true);
    let complete = &complete;

    cache
        .get_or_fetch_complete(
            &cache_key,
            cache::ttl::SEARCH,
            cache::is_market_open(),
            |_| complete.load(Ordering::Relaxed),
            || async move {
                let mut options = finance_query::LookupOptions::new()
                    .lookup_type(lookup_type)
                    .count(count)
                    .include_logo(logo);

                if let Some(r) = region {
                    options = options.region(r);
                }

                let mut result = finance::lookup(&query, &options).await?;
                super::translate(&mut result, lang.as_deref()).await?;

                // Yahoo's lookup endpoint only returns a lightweight document
                // shape (symbol/shortName/exchange/quoteType/price): enrich
                // each with a batch quote lookup so longName/changePercent/
                // previousClose aren't null. `sector`/`industry` stay null even
                // after enrichment: they live in Yahoo's assetProfile
                // quoteSummary module, which the lightweight batch quotes
                // endpoint doesn't include: populating them would need a full
                // per-symbol quoteSummary fetch per result, defeating the
                // point of `lookup` being a fast, cheap discovery call.
                let symbols: Vec<&str> = result.quotes.iter().map(|q| q.symbol.as_str()).collect();
                let quotes = if symbols.is_empty() {
                    finance_query::SymbolMap::new()
                } else {
                    let response = Tickers::builder(symbols).build().await?.quotes().await?;
                    complete.store(
                        enrichment_complete(response.errors.values()),
                        Ordering::Relaxed,
                    );
                    response.quotes
                };
                // `Quote`'s numeric fields are format-generic (`F::Value<f64>`)
                // and may serialize as `{"raw": .., "fmt": ..}` rather than a
                // bare number: `LookupQuote`'s fields are plain `f64`/`String`,
                // so normalize each enrichment value to the scalar shape
                // lookup expects instead of copying it through as-is.
                fn as_scalar(v: &serde_json::Value) -> Option<serde_json::Value> {
                    match v {
                        serde_json::Value::Object(o) => o.get("raw").cloned(),
                        serde_json::Value::Null => None,
                        other => Some(other.clone()),
                    }
                }

                let enriched_quotes: Vec<serde_json::Value> = result
                    .quotes
                    .iter()
                    .map(|lq| {
                        let mut v = serde_json::to_value(lq).unwrap_or_default();
                        if let Some(q) = quotes.get(&lq.symbol)
                            && let Ok(qv) = serde_json::to_value(q)
                            && let Some(obj) = v.as_object_mut()
                        {
                            for field in [
                                "longName",
                                "regularMarketChangePercent",
                                "regularMarketPreviousClose",
                            ] {
                                if obj.get(field).map(|f| f.is_null()).unwrap_or(true)
                                    && let Some(val) = qv.get(field).and_then(as_scalar)
                                {
                                    obj.insert(field.to_string(), val);
                                }
                            }
                        }
                        v
                    })
                    .collect();

                let mut result_json =
                    serde_json::to_value(&result).map_err(|e| Box::new(e) as ServiceError)?;
                if let Some(obj) = result_json.as_object_mut() {
                    obj.insert(
                        "quotes".to_string(),
                        serde_json::to_value(enriched_quotes)
                            .map_err(|e| Box::new(e) as ServiceError)?,
                    );
                }
                Ok(result_json)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query::LookupType;

    #[test]
    fn search_keys_differ_on_every_result_changing_argument() {
        let base = SearchFlags::default();
        let key = |flags, region| search_key("apple", 6, 0, flags, region, None);
        let plain = key(base, None);
        for flags in [
            SearchFlags {
                fuzzy: true,
                ..base
            },
            SearchFlags { logo: true, ..base },
            SearchFlags {
                research: true,
                ..base
            },
            SearchFlags {
                cultural: true,
                ..base
            },
        ] {
            assert_ne!(key(flags, None), plain);
        }
        assert_ne!(key(base, Some(Region::Canada)), plain);
    }

    #[test]
    fn lookup_keys_differ_on_region() {
        let key = |region| lookup_key("apple", LookupType::All, 25, false, region, None);
        assert_ne!(key(Some(Region::Canada)), key(None));
    }
}
