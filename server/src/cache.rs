//! Redis caching module for finance-query-server.
//!
//! Provides time-based caching with market-hours awareness.
//! Cache keys are prefixed with "v2:" to avoid conflicts with v1 Python server.
//! The segment after it versions the cached JSON, so entries written with
//! other key names are never read.

use serde::{Serialize, de::DeserializeOwned};
#[cfg(feature = "redis-cache")]
use std::sync::Arc;

#[cfg(feature = "redis-cache")]
use redis::aio::ConnectionManager;

/// Cache key prefix. Bump the format segment when a cached model's
/// serialized key names or value shapes change.
const CACHE_PREFIX: &str = "v2:f12:";

/// Cache TTL configuration based on data type
#[derive(Debug, Clone, Copy)]
pub struct CacheTtl {
    /// TTL when market is open (seconds)
    pub market_open: u64,
    /// TTL when market is closed (seconds) - data changes less frequently
    pub market_closed: u64,
    ceiling: u64,
}

impl CacheTtl {
    pub const fn new(market_open: u64, market_closed: u64) -> Self {
        Self {
            market_open,
            market_closed,
            ceiling: u64::MAX,
        }
    }

    /// This TTL, never longer than `seconds`.
    pub const fn at_most(self, seconds: u64) -> Self {
        Self {
            ceiling: seconds,
            ..self
        }
    }

    /// Get the appropriate TTL based on market status
    pub fn get(&self, market_open: bool) -> u64 {
        self.get_at(market_open, chrono::Utc::now())
    }

    /// A closed-market TTL that depends on market state ends at the next open,
    /// and is at least 1s since Redis rejects an expiry of 0.
    /// `market_open` is read before the fetch, so a session that opened
    /// while it ran also gets the open TTL.
    fn get_at(&self, market_open: bool, now: chrono::DateTime<chrono::Utc>) -> u64 {
        let ttl = if market_open || is_market_open_at(now) {
            self.market_open
        } else if self.market_closed <= self.market_open {
            self.market_closed
        } else {
            seconds_until_next_open(now)
                .map_or(self.market_closed, |s| s.clamp(1, self.market_closed))
        };
        ttl.min(self.ceiling)
    }
}

/// Predefined TTL configurations
pub mod ttl {
    use super::CacheTtl;

    /// Real-time price data: 10s open, 60s closed
    pub const QUOTES: CacheTtl = CacheTtl::new(10, 60);

    /// Market indices: 15s open, 180s closed
    pub const INDICES: CacheTtl = CacheTtl::new(15, 180);

    /// Market movers (actives/gainers/losers): 15s open, 1h closed
    pub const MOVERS: CacheTtl = CacheTtl::new(15, 3600);

    /// Historical data: 60s open, 10m closed
    pub const HISTORICAL: CacheTtl = CacheTtl::new(60, 600);

    /// Chart data: 60s open, 10m closed
    pub const CHART: CacheTtl = CacheTtl::new(60, 600);

    /// Spark data (batch sparklines): 30s open, 5m closed
    pub const SPARK: CacheTtl = CacheTtl::new(30, 300);

    /// Sector data: 5m open, 1h closed
    pub const SECTORS: CacheTtl = CacheTtl::new(300, 3600);

    /// News for symbol: 5m (no market dependency)
    pub const NEWS: CacheTtl = CacheTtl::new(300, 300);

    /// General news: 15m (no market dependency)
    pub const GENERAL_NEWS: CacheTtl = CacheTtl::new(900, 900);

    /// Holders data: 1h (no market dependency)
    pub const HOLDERS: CacheTtl = CacheTtl::new(3600, 3600);

    /// Analysis data: 1h (no market dependency)
    pub const ANALYSIS: CacheTtl = CacheTtl::new(3600, 3600);

    /// Financials: 24h (rarely changes)
    pub const FINANCIALS: CacheTtl = CacheTtl::new(86400, 86400);

    /// Earnings calls list: 24h
    pub const EARNINGS_LIST: CacheTtl = CacheTtl::new(86400, 86400);

    /// Earnings transcript: 7 days (immutable once published)
    pub const TRANSCRIPT: CacheTtl = CacheTtl::new(604800, 604800);

    /// Search results: 1h
    pub const SEARCH: CacheTtl = CacheTtl::new(3600, 3600);

    /// Options chain: 60s open, 10m closed
    pub const OPTIONS: CacheTtl = CacheTtl::new(60, 600);

    /// Indicators: 60s open, 10m closed
    pub const INDICATORS: CacheTtl = CacheTtl::new(60, 600);

    /// Market hours: 5m (changes throughout the day)
    pub const MARKET_HOURS: CacheTtl = CacheTtl::new(300, 300);

    /// Static metadata (quote type, currencies, exchanges): 24h
    pub const METADATA: CacheTtl = CacheTtl::new(86400, 86400);

    /// Metadata missing a field a flaky upstream supplies: 15m
    pub const INCOMPLETE_METADATA: CacheTtl = CacheTtl::new(900, 900);

    /// Ceiling for a per-sector list missing a sector: 2m
    pub const INCOMPLETE_SECTORS_MAX: u64 = 120;
}

/// Cache client wrapper
#[derive(Clone)]
pub struct Cache {
    #[cfg(feature = "redis-cache")]
    conn: Option<Arc<ConnectionManager>>,
}

impl Cache {
    /// Create a new cache instance
    #[cfg(feature = "redis-cache")]
    pub async fn new(redis_url: Option<&str>) -> Self {
        let conn = if let Some(url) = redis_url {
            match redis::Client::open(url) {
                Ok(client) => match ConnectionManager::new(client).await {
                    Ok(manager) => {
                        tracing::info!("Redis cache connected");
                        Some(Arc::new(manager))
                    }
                    Err(e) => {
                        tracing::warn!("Failed to connect to Redis: {}. Caching disabled.", e);
                        None
                    }
                },
                Err(e) => {
                    tracing::warn!("Invalid Redis URL: {}. Caching disabled.", e);
                    None
                }
            }
        } else {
            tracing::info!("No REDIS_URL configured. Caching disabled.");
            None
        };

        // The uncached fallback is otherwise invisible in production; expose
        // it as a gauge so monitoring can alert on it.
        crate::metrics::CACHE_BACKEND_CONNECTED.set(if conn.is_some() { 1.0 } else { 0.0 });

        Self { conn }
    }

    #[cfg(not(feature = "redis-cache"))]
    pub async fn new(_redis_url: Option<&str>) -> Self {
        tracing::info!("Redis cache feature not enabled. Caching disabled.");
        crate::metrics::CACHE_BACKEND_CONNECTED.set(0.0);
        Self {}
    }

    /// Build a cache key with the v2 prefix
    pub fn key(endpoint: &str, params: &[&str]) -> String {
        if params.is_empty() {
            format!("{}{}", CACHE_PREFIX, endpoint)
        } else {
            format!("{}{}:{}", CACHE_PREFIX, endpoint, params.join(":"))
        }
    }

    /// Key for a batch fetch under `endpoint`. Batch responses have their own
    /// shape, so they never share an entry with the single-symbol key.
    pub fn batch_key(endpoint: &str, symbols: &[impl AsRef<str>], params: &[&str]) -> String {
        let symbols_key = Self::symbols_key(symbols);
        let parts: Vec<&str> = std::iter::once(symbols_key.as_str())
            .chain(params.iter().copied())
            .collect();
        Self::key(&format!("batch-{endpoint}"), &parts)
    }

    /// Cache-key segment for a symbol list: distinct spellings, folded to their
    /// ticker key before sorting, so `["aapl", "MSFT"]` and `["AAPL", "msft"]`
    /// share one entry while `TpC` stays apart from `TPC`. A list holding two
    /// casings of one symbol keeps its spellings, since its response answers
    /// each casing separately.
    pub fn symbols_key(symbols: &[impl AsRef<str>]) -> String {
        let mut spellings: Vec<&str> = symbols.iter().map(AsRef::as_ref).collect();
        spellings.sort_unstable();
        spellings.dedup();
        let mut upper: Vec<String> = spellings
            .iter()
            .map(|s| finance_query::ticker_key(s).into_owned())
            .collect();
        upper.sort_unstable();
        if upper.windows(2).any(|pair| pair[0] == pair[1]) {
            return spellings.join(",");
        }
        upper.join(",")
    }

    /// Get a value from cache
    #[cfg(feature = "redis-cache")]
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let conn = self.conn.as_ref()?;
        let mut conn = conn.as_ref().clone();

        let timer = crate::metrics::CacheTimer::new("get");

        match redis::cmd("GET")
            .arg(key)
            .query_async::<Option<String>>(&mut conn)
            .await
        {
            Ok(Some(data)) => match serde_json::from_str(&data) {
                Ok(value) => {
                    tracing::debug!(key = %key, "Cache HIT");
                    crate::metrics::CACHE_HITS.inc();
                    timer.observe();
                    Some(value)
                }
                Err(e) => {
                    tracing::warn!(key = %key, error = %e, "Cache deserialize error");
                    timer.observe();
                    None
                }
            },
            Ok(None) => {
                tracing::debug!(key = %key, "Cache MISS");
                crate::metrics::CACHE_MISSES.inc();
                timer.observe();
                None
            }
            Err(e) => {
                tracing::warn!(key = %key, error = %e, "Cache GET error");
                crate::metrics::CACHE_ERRORS
                    .with_label_values(&["get"])
                    .inc();
                timer.observe();
                None
            }
        }
    }

    #[cfg(not(feature = "redis-cache"))]
    pub async fn get<T: DeserializeOwned>(&self, _key: &str) -> Option<T> {
        None
    }

    /// Set a value in cache with TTL
    #[cfg(feature = "redis-cache")]
    pub async fn set<T: Serialize>(&self, key: &str, value: &T, ttl_seconds: u64) {
        let Some(conn) = self.conn.as_ref() else {
            return;
        };

        let mut conn = conn.as_ref().clone();
        let timer = crate::metrics::CacheTimer::new("set");

        let data = match serde_json::to_string(value) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(key = %key, error = %e, "Cache serialize error");
                timer.observe();
                return;
            }
        };

        if let Err(e) = redis::cmd("SETEX")
            .arg(key)
            .arg(ttl_seconds)
            .arg(&data)
            .query_async::<()>(&mut conn)
            .await
        {
            tracing::warn!(key = %key, error = %e, "Cache SET error");
            crate::metrics::CACHE_ERRORS
                .with_label_values(&["set"])
                .inc();
        } else {
            tracing::debug!(key = %key, ttl = ttl_seconds, "Cache SET");
        }

        timer.observe();
    }

    #[cfg(not(feature = "redis-cache"))]
    pub async fn set<T: Serialize>(&self, _key: &str, _value: &T, _ttl_seconds: u64) {}

    /// Get or fetch: returns cached value or fetches and caches it
    pub async fn get_or_fetch<T, F, Fut>(
        &self,
        key: &str,
        ttl: CacheTtl,
        market_open: bool,
        fetch: F,
    ) -> Result<T, Box<dyn std::error::Error + Send + Sync>>
    where
        T: Serialize + DeserializeOwned + Clone,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, Box<dyn std::error::Error + Send + Sync>>>,
    {
        self.get_or_fetch_complete(key, ttl, market_open, |_| true, fetch)
            .await
    }

    /// [`Self::get_or_fetch`], returning but not caching a value that `complete`
    /// rejects.
    pub async fn get_or_fetch_complete<T, F, Fut>(
        &self,
        key: &str,
        ttl: CacheTtl,
        market_open: bool,
        complete: impl FnOnce(&serde_json::Value) -> bool,
        fetch: F,
    ) -> Result<T, Box<dyn std::error::Error + Send + Sync>>
    where
        T: Serialize + DeserializeOwned + Clone,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, Box<dyn std::error::Error + Send + Sync>>>,
    {
        self.get_or_fetch_with(
            key,
            market_open,
            |json| complete(json).then_some(ttl),
            fetch,
        )
        .await
    }

    /// [`Self::get_or_fetch`] with the TTL chosen from the fetched value;
    /// `None` returns the value without caching it.
    pub async fn get_or_fetch_with<T, F, Fut>(
        &self,
        key: &str,
        market_open: bool,
        ttl: impl FnOnce(&serde_json::Value) -> Option<CacheTtl>,
        fetch: F,
    ) -> Result<T, Box<dyn std::error::Error + Send + Sync>>
    where
        T: Serialize + DeserializeOwned + Clone,
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, Box<dyn std::error::Error + Send + Sync>>>,
    {
        // Try cache first
        if let Some(cached) = self.get::<T>(key).await {
            return Ok(cached);
        }

        // Fetch fresh data
        let value = fetch().await?;

        // Cache the result
        if let Ok(json) = serde_json::to_value(&value)
            && let Some(ttl) = ttl(&json)
            && let Some(ttl_seconds) = write_ttl(&json, ttl, market_open)
        {
            self.set(key, &json, ttl_seconds).await;
        }

        Ok(value)
    }
}

/// TTL to cache `value` with, or `None` when it must not be cached.
/// Batch responses carrying per-symbol errors are skipped so a transient failure is not pinned.
pub(crate) fn write_ttl(
    value: &serde_json::Value,
    ttl: CacheTtl,
    market_open: bool,
) -> Option<u64> {
    let has_errors = match value.get("errors") {
        Some(serde_json::Value::Object(errors)) => !errors.is_empty(),
        Some(serde_json::Value::Array(errors)) => !errors.is_empty(),
        _ => false,
    };
    (!has_errors).then(|| ttl.get(market_open))
}

/// Seconds from `now` until the next weekday 09:30 in New York.
fn seconds_until_next_open(now: chrono::DateTime<chrono::Utc>) -> Option<u64> {
    use chrono::{Datelike, TimeZone};
    use chrono_tz::America::New_York;

    let today = now.with_timezone(&New_York).date_naive();
    today
        .iter_days()
        .take(8)
        .filter(|day| !matches!(day.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun))
        .filter_map(|day| {
            New_York
                .from_local_datetime(&day.and_hms_opt(9, 30, 0)?)
                .single()
        })
        .find(|open| *open > now)
        .and_then(|open| u64::try_from((open.to_utc() - now).num_seconds()).ok())
}

/// Check if US stock market is currently open (9:30 AM - 4:00 PM ET, Mon-Fri)
pub fn is_market_open() -> bool {
    is_market_open_at(chrono::Utc::now())
}

fn is_market_open_at(now: chrono::DateTime<chrono::Utc>) -> bool {
    use chrono::{Datelike, Timelike};
    use chrono_tz::America::New_York;

    let now_et = now.with_timezone(&New_York);
    let weekday = now_et.weekday();

    // Weekend check
    if weekday == chrono::Weekday::Sat || weekday == chrono::Weekday::Sun {
        return false;
    }

    let hour = now_et.hour();
    let minute = now_et.minute();

    // Market hours: 9:30 AM - 4:00 PM ET
    let after_open = hour > 9 || (hour == 9 && minute >= 30);
    let before_close = hour < 16;

    after_open && before_close
}

const CRYPTO_QUOTE_CURRENCIES: &[&str] =
    &["USD", "USDT", "USDC", "EUR", "GBP", "JPY", "BTC", "ETH"];

/// Whether `symbol` names an instrument that trades outside US market hours:
/// a crypto pair (`BTC-USD`), a currency pair (`EURUSD=X`) or a futures
/// contract (`ES=F`).
fn trades_round_the_clock(symbol: &str) -> bool {
    let symbol = symbol.to_ascii_uppercase();
    symbol.ends_with("=X")
        || symbol.ends_with("=F")
        || symbol.rsplit_once('-').is_some_and(|(base, quote)| {
            !base.is_empty() && CRYPTO_QUOTE_CURRENCIES.contains(&quote)
        })
}

/// Whether any of `symbols` is trading now: round-the-clock instruments
/// always are, everything else follows US market hours.
pub fn is_market_open_for(symbols: &[impl AsRef<str>]) -> bool {
    is_market_open_for_at(symbols, chrono::Utc::now())
}

fn is_market_open_for_at(symbols: &[impl AsRef<str>], now: chrono::DateTime<chrono::Utc>) -> bool {
    symbols
        .iter()
        .any(|symbol| trades_round_the_clock(symbol.as_ref()))
        || is_market_open_at(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cache_key_generation() {
        assert_eq!(Cache::key("quotes", &["AAPL"]), "v2:f12:quotes:AAPL");
        assert_eq!(
            Cache::key("quotes", &["AAPL", "NVDA"]),
            "v2:f12:quotes:AAPL:NVDA"
        );
        assert_eq!(Cache::key("indices", &[]), "v2:f12:indices");
        assert_eq!(
            Cache::key("chart", &["AAPL", "1d", "1mo"]),
            "v2:f12:chart:AAPL:1d:1mo"
        );
    }

    #[test]
    fn a_one_symbol_batch_never_shares_the_single_symbol_entry() {
        for endpoint in ["dividends", "splits", "capital-gains", "options"] {
            assert_ne!(
                Cache::batch_key(endpoint, &["aapl"], &["1y"]),
                Cache::key(endpoint, &["AAPL", "1y"])
            );
        }
        assert_eq!(
            Cache::batch_key("indicators", &["msft", "AAPL"], &["1d", "1y"]),
            "v2:f12:batch-indicators:AAPL,MSFT:1d:1y"
        );
    }

    fn at(rfc3339: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(rfc3339)
            .unwrap()
            .to_utc()
    }

    #[test]
    fn a_closed_ttl_ends_at_the_next_open() {
        let ttl = ttl::MOVERS.get_at(false, at("2026-12-28T14:29:30Z"));
        assert!(ttl <= 30, "{ttl}");
    }

    #[test]
    fn a_closed_ttl_written_before_the_open_stops_at_it() {
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-25T22:00:00Z")), 3600);
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-28T13:30:00Z")), 3600);
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-28T14:00:00Z")), 1800);
    }

    #[test]
    fn a_closed_ttl_in_the_last_second_before_the_open_is_at_least_one() {
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-28T14:29:59.900Z")), 1);
    }

    #[test]
    fn a_fetch_that_ends_after_the_open_gets_the_open_ttl() {
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-28T14:30:03Z")), 15);
    }

    #[test]
    fn a_weekend_keeps_the_full_closed_ttl() {
        assert_eq!(ttl::MOVERS.get_at(false, at("2026-12-26T15:00:00Z")), 3600);
    }

    #[test]
    fn a_ttl_with_no_market_dependency_is_not_capped() {
        let now = at("2026-12-28T14:29:30Z");
        assert_eq!(ttl::TRANSCRIPT.get_at(false, now), 604800);
        assert_eq!(ttl::MOVERS.get_at(true, now), 15);
    }

    #[test]
    fn test_ttl_market_hours() {
        let ttl = CacheTtl::new(10, 60);
        let saturday = at("2026-12-26T15:00:00Z");
        assert_eq!(ttl.get_at(true, saturday), 10);
        assert_eq!(ttl.get_at(false, saturday), 60);
    }

    #[test]
    fn batch_with_errors_is_not_cached() {
        let value = serde_json::json!({
            "quotes": { "AAPL": {} },
            "errors": { "BADSYM": { "category": "not_found", "message": "not found" } },
        });
        assert_eq!(write_ttl(&value, ttl::QUOTES, true), None);
        assert_eq!(write_ttl(&value, ttl::QUOTES, false), None);
    }

    #[test]
    fn batch_without_errors_keeps_ttl() {
        let value = serde_json::json!({ "quotes": { "AAPL": {} }, "errors": {} });
        assert_eq!(write_ttl(&value, ttl::QUOTES, true), Some(10));
        assert!(write_ttl(&value, ttl::QUOTES, false).is_some());
    }

    #[test]
    fn non_batch_value_keeps_ttl() {
        let value = serde_json::json!({ "symbol": "AAPL" });
        assert_eq!(write_ttl(&value, ttl::QUOTES, true), Some(10));
    }

    #[test]
    fn empty_array_or_null_errors_keep_ttl() {
        for errors in [serde_json::json!([]), serde_json::Value::Null] {
            let value = serde_json::json!({ "quotes": {}, "errors": errors });
            assert_eq!(write_ttl(&value, ttl::QUOTES, true), Some(10));
        }
    }

    #[test]
    fn nested_errors_field_keeps_ttl() {
        let value = serde_json::json!({ "quote": { "errors": ["x"] } });
        assert_eq!(write_ttl(&value, ttl::QUOTES, true), Some(10));
    }

    #[test]
    fn symbols_key_keeps_two_casings_of_one_symbol_apart() {
        assert_ne!(
            Cache::symbols_key(&["aapl", "AAPL"]),
            Cache::symbols_key(&["AAPL", "AAPL"])
        );
        assert_eq!(
            Cache::symbols_key(&["AAPL", "AAPL"]),
            Cache::symbols_key(&["AAPL"])
        );
        assert_eq!(
            Cache::symbols_key(&["aapl", "AAPL"]),
            Cache::symbols_key(&["AAPL", "aapl", "aapl"])
        );
    }

    #[test]
    fn symbols_key_folds_ascii_case_only() {
        assert_ne!(
            Cache::symbols_key(&["m\u{17f}ft"]),
            Cache::symbols_key(&["MSFT"])
        );
    }

    #[test]
    fn symbols_key_keeps_a_preferred_share_apart_from_its_uppercase_ticker() {
        assert_ne!(Cache::symbols_key(&["TpC"]), Cache::symbols_key(&["TPC"]));
        assert_eq!(Cache::symbols_key(&["tpc"]), Cache::symbols_key(&["TPC"]));
        assert_eq!(Cache::symbols_key(&["TPC", "TpC"]), "TPC,TpC");
        assert_ne!(
            Cache::batch_key("quotes", &["TpC"], &[]),
            Cache::batch_key("quotes", &["TPC"], &[])
        );
    }

    #[test]
    fn symbols_key_ignores_input_case() {
        assert_eq!(Cache::symbols_key(&["aapl", "MSFT"]), "AAPL,MSFT");
        assert_eq!(
            Cache::symbols_key(&["AAPL", "msft"]),
            Cache::symbols_key(&["msft", "aapl"])
        );
    }

    fn saturday_afternoon() -> chrono::DateTime<chrono::Utc> {
        "2026-12-26T15:00:00Z".parse().unwrap()
    }

    #[test]
    fn crypto_forex_and_futures_symbols_trade_round_the_clock() {
        for symbol in ["BTC-USD", "eth-usd", "SOL-EUR", "EURUSD=X", "ES=F", "gc=f"] {
            assert!(trades_round_the_clock(symbol), "{symbol}");
        }
        for symbol in ["AAPL", "BRK-B", "BF-B", "^GSPC", "SHOP.TO", ""] {
            assert!(!trades_round_the_clock(symbol), "{symbol}");
        }
    }

    #[test]
    fn a_saturday_btc_chart_uses_the_open_market_ttl() {
        let open = is_market_open_for_at(&["BTC-USD"], saturday_afternoon());
        assert_eq!(ttl::CHART.get(open), 60);
    }

    #[test]
    fn a_saturday_equity_chart_keeps_the_closed_market_ttl() {
        let open = is_market_open_for_at(&["AAPL"], saturday_afternoon());
        assert_eq!(ttl::CHART.get_at(open, saturday_afternoon()), 600);
    }

    #[test]
    fn a_batch_with_one_round_the_clock_symbol_uses_the_open_ttl() {
        assert!(is_market_open_for_at(
            &["AAPL", "ETH-USD"],
            saturday_afternoon()
        ));
    }
}
