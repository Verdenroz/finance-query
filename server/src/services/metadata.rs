use crate::cache::{self, Cache};
use chrono::{DateTime, Datelike, TimeZone, Utc, Weekday};
use chrono_tz::America::New_York;
use finance_query::ticker_key;
use finance_query::{Region, Ticker, finance};

use super::{ServiceError, ServiceResult};

pub async fn get_currencies(cache: &Cache) -> ServiceResult {
    let cache_key = Cache::key("currencies", &[]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::METADATA,
            cache::is_market_open(),
            || async {
                let currencies = finance::currencies().await?;
                serde_json::to_value(currencies).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_exchanges(cache: &Cache) -> ServiceResult {
    let cache_key = Cache::key("exchanges", &[]);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::METADATA,
            cache::is_market_open(),
            || async {
                let exchanges = finance::exchanges().await?;
                serde_json::to_value(&exchanges).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

pub async fn get_hours(cache: &Cache, region: Option<Region>) -> ServiceResult {
    let region_display = region.map(|r| r.region()).unwrap_or("US");
    let cache_key = Cache::key("hours", &[region_display]);

    if let Some(cached) = cache.get::<serde_json::Value>(&cache_key).await {
        return Ok(cached);
    }
    let value = serde_json::to_value(finance::hours(region).await?)?;
    let max_ttl = cache::ttl::MARKET_HOURS.get(cache::is_market_open());
    cache
        .set(&cache_key, &value, hours_ttl(&value, Utc::now(), max_ttl))
        .await;
    Ok(value)
}

/// Seconds to cache an hours response: `max_ttl`, cut short by the next
/// session open or close it reports (early closes included) or, failing
/// those, the next regular US open or close.
fn hours_ttl(value: &serde_json::Value, now: DateTime<Utc>, max_ttl: u64) -> u64 {
    let next_regular = next_us_session_change(now);
    let now = now.timestamp();
    let reported = value["markets"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|market| [market["open"].as_i64(), market["close"].as_i64()])
        .flatten();
    reported
        .chain(next_regular)
        .filter(|at| *at > now)
        .map(|at| (at - now).unsigned_abs())
        .fold(max_ttl, u64::min)
}

/// The next weekday 09:30 or 16:00 in New York after `now`, epoch seconds.
fn next_us_session_change(now: DateTime<Utc>) -> Option<i64> {
    now.with_timezone(&New_York)
        .date_naive()
        .iter_days()
        .take(4)
        .filter(|day| !matches!(day.weekday(), Weekday::Sat | Weekday::Sun))
        .flat_map(|day| [day.and_hms_opt(9, 30, 0), day.and_hms_opt(16, 0, 0)])
        .flatten()
        .filter_map(|at| New_York.from_local_datetime(&at).single())
        .find(|at| *at > now)
        .map(|at| at.timestamp())
}

pub async fn get_quote_type(cache: &Cache, symbol: &str) -> ServiceResult {
    let cache_key = Cache::key("quote-type", &[&*ticker_key(symbol)]);
    let symbol = symbol.to_string();

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::METADATA,
            cache::is_market_open(),
            || async move {
                let ticker = Ticker::new(&symbol).await?;
                let response = ticker.quote_type().await?;
                serde_json::to_value(&response).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rfc3339: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(rfc3339).unwrap().to_utc()
    }

    fn no_times() -> serde_json::Value {
        serde_json::json!({ "markets": [{ "id": "us", "status": "CLOSED" }] })
    }

    #[test]
    fn hours_cached_before_the_open_expire_at_the_open() {
        let ttl = hours_ttl(&no_times(), at("2026-12-28T09:28:00-05:00"), 300);
        assert!(ttl <= 120, "{ttl}");
    }

    #[test]
    fn hours_cached_before_the_close_expire_at_the_close() {
        let ttl = hours_ttl(&no_times(), at("2026-12-28T15:58:00-05:00"), 300);
        assert_eq!(ttl, 120);
    }

    #[test]
    fn hours_cached_before_a_reported_early_close_expire_at_it() {
        let close = at("2026-12-24T13:00:00-05:00").timestamp();
        let value = serde_json::json!({
            "markets": [{ "id": "us", "status": "REGULAR", "open": close - 12_600, "close": close }]
        });
        assert_eq!(hours_ttl(&value, at("2026-12-24T12:58:00-05:00"), 300), 120);
    }

    #[test]
    fn hours_cached_mid_session_keep_the_full_ttl() {
        assert_eq!(
            hours_ttl(&no_times(), at("2026-12-28T12:00:00-05:00"), 300),
            300
        );
        assert_eq!(
            hours_ttl(&no_times(), at("2026-12-26T12:00:00-05:00"), 300),
            300
        );
    }
}
