use chrono::{Datelike, NaiveDate};
use chrono_tz::America::New_York;
use std::future::Future;
use std::sync::Arc;

use crate::cache::{self, Cache};
use finance_query::Providers;

use super::{ServiceError, ServiceResult};

fn series_key(series_id: &str) -> String {
    Cache::key("fred_series", &[&series_id.to_ascii_uppercase()])
}

fn series_as_of_key(series_id: &str, date: NaiveDate) -> String {
    Cache::key(
        "fred_series_as_of",
        &[&series_id.to_ascii_uppercase(), &date.to_string()],
    )
}

pub async fn get_series(cache: &Cache, series_id: &str) -> ServiceResult {
    let cache_key = series_key(series_id);
    let id = series_id.to_string();

    cache
        .get_or_fetch(&cache_key, cache::ttl::ANALYSIS, false, || async move {
            let series = finance_query::fred::series(&id).await?;
            serde_json::to_value(&series).map_err(|e| Box::new(e) as ServiceError)
        })
        .await
}

/// Treasury yields for `year`, or for the current New York year when `None`,
/// falling back to the previous year until Treasury publishes the current one.
pub async fn get_treasury_yields(cache: &Cache, year: Option<u32>) -> ServiceResult {
    let current = chrono::Utc::now().with_timezone(&New_York).year() as u32;
    with_fallback(year, current, |year| cached_yields(cache, year, current)).await
}

async fn with_fallback<F, Fut>(year: Option<u32>, current: u32, fetch: F) -> ServiceResult
where
    F: Fn(u32) -> Fut,
    Fut: Future<Output = ServiceResult>,
{
    if let Some(year) = year {
        return fetch(year).await;
    }
    let json = fetch(current).await?;
    if is_empty(&json) {
        fetch(current - 1).await
    } else {
        Ok(json)
    }
}

async fn cached_yields(cache: &Cache, year: u32, current: u32) -> ServiceResult {
    let cache_key = Cache::key("treasury_yields", &[&year.to_string()]);

    cache
        .get_or_fetch_complete(
            &cache_key,
            yields_ttl(year, current),
            false,
            |json| !is_empty(json),
            || async move {
                let yields = finance_query::fred::treasury_yields(year).await?;
                serde_json::to_value(&yields).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

/// The current and previous years still gain rows, so only older years cache for a day.
fn yields_ttl(year: u32, current: u32) -> cache::CacheTtl {
    if year >= current - 1 {
        cache::ttl::ANALYSIS
    } else {
        cache::ttl::METADATA
    }
}

fn is_empty(json: &serde_json::Value) -> bool {
    json.as_array().is_some_and(Vec::is_empty)
}

/// A series as it stood on `date`. FRED/ALFRED's point-in-time vintage view.
pub async fn get_series_as_of(
    cache: &Cache,
    providers: &Arc<Providers>,
    series_id: &str,
    date: NaiveDate,
) -> ServiceResult {
    let cache_key = series_as_of_key(series_id, date);
    let providers = Arc::clone(providers);
    let id = series_id.to_string();
    cache
        .get_or_fetch(&cache_key, cache::ttl::ANALYSIS, false, || async move {
            let series = providers.economic(&id).as_of(date).await?;
            let mut json = serde_json::to_value(&series)?;
            // The GraphQL series type reads `id`, as the latest-values payload has it.
            json["id"] = json["seriesId"].take();
            Ok(json)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn resolve(year: Option<u32>, published: &[u32]) -> (serde_json::Value, Vec<u32>) {
        let asked = std::sync::Mutex::new(Vec::new());
        let json = with_fallback(year, 2027, |year| {
            asked.lock().unwrap().push(year);
            let rows = if published.contains(&year) {
                json!([{ "year": year }])
            } else {
                json!([])
            };
            async move { Ok(rows) }
        })
        .await
        .unwrap();
        (json, asked.into_inner().unwrap())
    }

    #[tokio::test]
    async fn no_year_falls_back_until_the_current_year_is_published() {
        assert_eq!(
            resolve(None, &[2026]).await,
            (json!([{ "year": 2026 }]), vec![2027, 2026])
        );
        assert_eq!(
            resolve(None, &[2026, 2027]).await,
            (json!([{ "year": 2027 }]), vec![2027])
        );
    }

    #[tokio::test]
    async fn an_explicit_current_year_stays_empty() {
        assert_eq!(resolve(Some(2027), &[2026]).await, (json!([]), vec![2027]));
    }

    #[test]
    fn series_keys_fold_ascii_case_only() {
        assert_eq!(series_key("dgs10"), series_key("DGS10"));
        assert_ne!(series_key("dg\u{17f}10"), series_key("DGS10"));
        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        assert_eq!(
            series_as_of_key("dgs10", date),
            series_as_of_key("DGS10", date)
        );
        assert_ne!(
            series_as_of_key("dg\u{17f}10", date),
            series_as_of_key("DGS10", date)
        );
    }

    #[test]
    fn only_finished_years_cache_for_a_day() {
        let day = cache::ttl::METADATA.market_closed;
        assert!(yields_ttl(2027, 2027).market_closed < day);
        assert!(yields_ttl(2026, 2027).market_closed < day);
        assert_eq!(yields_ttl(2025, 2027).market_closed, day);
    }
}
