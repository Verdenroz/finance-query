//! Shared utility functions for ticker and tickers modules.

use crate::constants::TimeRange;
use crate::models::chart::{CapitalGain, Dividend, Split};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, RwLock};
// tokio's Instant tracks the runtime clock, so TTL expiry is testable under
// `tokio::time::pause`. Outside tests it is std::time::Instant.
use tokio::time::Instant;

/// Per-key mutex map that collapses concurrent identical cache misses into a
/// single in-flight fetch, so N callers missing the same key don't each issue
/// their own upstream request.
pub struct FetchGuards<K> {
    guards: RwLock<HashMap<K, Arc<Mutex<()>>>>,
}

impl<K: Eq + Hash + Clone> Default for FetchGuards<K> {
    fn default() -> Self {
        Self {
            guards: RwLock::new(HashMap::new()),
        }
    }
}

impl<K: Eq + Hash + Clone> FetchGuards<K> {
    /// Run `action` while holding the lock for `key`, so concurrent callers
    /// with the same key serialize instead of each fetching independently.
    /// `action` is expected to recheck the cache after acquiring the lock,
    /// since a concurrent holder may have just populated it.
    pub async fn dedup<T, Fut>(&self, key: K, action: impl FnOnce() -> Fut) -> T
    where
        Fut: std::future::Future<Output = T>,
    {
        let guard = {
            let mut g = self.guards.write().await;
            Arc::clone(g.entry(key.clone()).or_default())
        };
        let _g = guard.lock().await;
        let result = action().await;

        // Remove only when we're the last holder; a waiter that already
        // cloned this Arc must still find it, not a fresh mutex.
        drop(_g);
        drop(guard);
        {
            let mut guards = self.guards.write().await;
            if guards.get(&key).is_some_and(|g| Arc::strong_count(g) == 1) {
                guards.remove(&key);
            }
        }
        result
    }
}

/// Default number of entries before we trigger an eviction sweep.
///
/// Eviction only runs when the map exceeds this size, amortizing the O(n)
/// retain cost across many inserts instead of running on every single write.
///
/// This is a floor, not a ceiling: a handle whose working set is inherently
/// larger (a `Tickers` basket keys one entry per symbol) raises it via
/// [`eviction_threshold_for`], or the cache could never hold a full working set
/// and would never produce a hit.
pub const EVICTION_THRESHOLD: usize = 64;

/// Eviction threshold for a cache whose working set is `working_set` entries.
///
/// Sized so a full working set survives a sweep: eviction keeps the newest half,
/// so the threshold must be at least twice the working set.
#[inline]
pub fn eviction_threshold_for(working_set: usize) -> usize {
    EVICTION_THRESHOLD.max(working_set.saturating_mul(2))
}

/// Default TTL for handles that don't call `.cache(ttl)` explicitly. The
/// server caches quotes for 10 seconds while the market is open and at most
/// 60 while it is closed.
pub const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(60);

/// How long a cached response stays usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMode {
    /// Cache until the owning handle is dropped.
    Lifetime,
    /// Cache for a bounded duration.
    Ttl(Duration),
    /// Never cache.
    Off,
}

impl Default for CacheMode {
    fn default() -> Self {
        Self::Ttl(DEFAULT_CACHE_TTL)
    }
}

impl CacheMode {
    #[inline]
    pub fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Wrapper that tracks when a cached value was fetched.
///
/// Stores the value directly. Callers must clone on read, which is appropriate
/// for our access patterns where cached data is typically consumed immediately.
pub struct CacheEntry<T> {
    /// The cached value.
    pub value: T,
    /// Timestamp when this entry was created.
    fetched_at: Instant,
}

impl<T> CacheEntry<T> {
    /// Create a new cache entry with the current timestamp.
    #[inline]
    pub fn new(value: T) -> Self {
        Self {
            value,
            fetched_at: Instant::now(),
        }
    }

    /// Returns `true` if the entry is still usable under `mode`.
    #[inline]
    pub fn is_fresh(&self, mode: CacheMode) -> bool {
        match mode {
            CacheMode::Lifetime => true,
            CacheMode::Ttl(ttl) => self.fetched_at.elapsed() < ttl,
            CacheMode::Off => false,
        }
    }

    /// Returns `true` if the entry exists and is still usable under `mode`.
    #[inline]
    pub fn is_fresh_entry(entry: Option<&CacheEntry<T>>, mode: CacheMode) -> bool {
        matches!(entry, Some(e) if e.is_fresh(mode))
    }
}

/// Insert into a map cache, evicting first if the map has grown past
/// `threshold`. No-op when caching is off.
///
/// `threshold` comes from [`eviction_threshold_for`] so a handle with a large
/// working set (a `Tickers` basket of more than 32 symbols) can still hold
/// every key it needs at once.
pub fn cache_insert<K: Eq + Hash, V>(
    map: &mut HashMap<K, CacheEntry<V>>,
    key: K,
    value: V,
    mode: CacheMode,
    threshold: usize,
) {
    if !mode.enabled() {
        return;
    }
    if map.len() >= threshold {
        evict(map, mode, threshold);
    }
    map.insert(key, CacheEntry::new(value));
}

fn evict<K: Eq + Hash, V>(map: &mut HashMap<K, CacheEntry<V>>, mode: CacheMode, threshold: usize) {
    map.retain(|_, entry| entry.is_fresh(mode));
    if map.len() < threshold {
        return;
    }
    // Lifetime entries never go stale, so fall back to keeping the newest half by
    // fetch time. The survivor budget is a count, not just a timestamp cutoff:
    // a coarse or paused clock gives every entry the same `Instant`, and a pure
    // cutoff comparison would then retain all of them and never evict.
    let keep = (threshold / 2).max(1);
    let mut times: Vec<Instant> = map.values().map(|e| e.fetched_at).collect();
    times.sort_unstable();
    let cutoff = times[times.len() - keep];
    let mut kept = 0usize;
    map.retain(|_, entry| {
        let survives = entry.fetched_at >= cutoff && kept < keep;
        kept += usize::from(survives);
        survives
    });
}

/// Trait for types with a timestamp field
#[doc(hidden)]
pub trait HasTimestamp {
    /// Returns the Unix timestamp
    fn timestamp(&self) -> i64;
}

impl HasTimestamp for Dividend {
    fn timestamp(&self) -> i64 {
        self.timestamp
    }
}

impl HasTimestamp for Split {
    fn timestamp(&self) -> i64 {
        self.timestamp
    }
}

impl HasTimestamp for CapitalGain {
    fn timestamp(&self) -> i64 {
        self.timestamp
    }
}

/// Calculate cutoff timestamp for a given time range
pub fn range_to_cutoff(range: TimeRange) -> i64 {
    cutoff_at(range, chrono::Utc::now())
}

/// The cutoff for `range` at `now`. Year-to-date starts at midnight UTC on
/// January 1 of the New York year.
fn cutoff_at(range: TimeRange, now: chrono::DateTime<chrono::Utc>) -> i64 {
    use chrono::Datelike;
    match range {
        TimeRange::YearToDate => {
            let year = crate::models::calendar::release::new_york_date(now).year();
            chrono::NaiveDate::from_ymd_opt(year, 1, 1)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map_or(0, |d| d.and_utc().timestamp())
        }
        TimeRange::Max => 0, // No cutoff
        range => now.timestamp() - range.approx_duration_secs(),
    }
}

/// Filter a list of timestamped items by time range
pub fn filter_by_range<T: HasTimestamp>(items: Vec<T>, range: TimeRange) -> Vec<T> {
    match range {
        TimeRange::Max => items,
        range => {
            let cutoff = range_to_cutoff(range);
            items
                .into_iter()
                .filter(|item| item.timestamp() >= cutoff)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_to_date_on_new_years_eve_evening_keeps_the_new_york_year() {
        let evening = "2027-01-01T01:30:00Z".parse().unwrap();
        let jan_1_2026 = 1_767_225_600;

        assert_eq!(cutoff_at(TimeRange::YearToDate, evening), jan_1_2026);
    }

    #[test]
    fn lifetime_mode_is_always_fresh() {
        let entry = CacheEntry::new(1u32);
        assert!(entry.is_fresh(CacheMode::Lifetime));
    }

    #[test]
    fn off_mode_is_never_fresh() {
        let entry = CacheEntry::new(1u32);
        assert!(!entry.is_fresh(CacheMode::Off));
        assert!(!CacheEntry::is_fresh_entry(Some(&entry), CacheMode::Off));
    }

    #[test]
    fn ttl_mode_is_fresh_within_window() {
        let entry = CacheEntry::new(1u32);
        assert!(entry.is_fresh(CacheMode::Ttl(Duration::from_secs(60))));
        assert!(!entry.is_fresh(CacheMode::Ttl(Duration::ZERO)));
    }

    #[test]
    fn missing_entry_is_never_fresh() {
        assert!(!CacheEntry::<u32>::is_fresh_entry(
            None,
            CacheMode::Lifetime
        ));
    }

    #[test]
    fn off_mode_writes_nothing() {
        let mut map: HashMap<u32, CacheEntry<u32>> = HashMap::new();
        cache_insert(&mut map, 1, 1, CacheMode::Off, EVICTION_THRESHOLD);
        assert!(map.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn eviction_survives_a_frozen_clock() {
        // Under `tokio::time::pause` every entry shares one `Instant`. A pure
        // timestamp cutoff would retain all of them, so the cap must be enforced
        // by count as well.
        let mut map: HashMap<u32, CacheEntry<u32>> = HashMap::new();
        for i in 0..500u32 {
            cache_insert(&mut map, i, i, CacheMode::Lifetime, EVICTION_THRESHOLD);
        }
        assert!(
            map.len() <= EVICTION_THRESHOLD,
            "cache grew to {} with a frozen clock",
            map.len()
        );
        assert!(map.contains_key(&499), "newest entry must survive");
    }

    #[test]
    fn a_large_working_set_survives_eviction_intact() {
        // A `Tickers` basket keys one entry per symbol and only serves a hit when
        // every symbol is fresh. With the fixed 64-entry cap, a 100-symbol basket
        // was trimmed to 32 on every pass and never registered a single hit.
        let symbols = 100usize;
        let threshold = eviction_threshold_for(symbols);
        let mut map: HashMap<u32, CacheEntry<u32>> = HashMap::new();
        for i in 0..symbols as u32 {
            cache_insert(&mut map, i, i, CacheMode::Lifetime, threshold);
        }
        assert_eq!(map.len(), symbols, "the whole basket must stay cached");
        assert!(
            (0..symbols as u32).all(|i| map.contains_key(&i)),
            "every symbol must be present for all_cached to hit"
        );
    }

    #[test]
    fn a_large_working_set_is_still_bounded() {
        // Scaling the threshold must not turn the cache into an unbounded map:
        // rewriting the basket many times over still evicts.
        let threshold = eviction_threshold_for(100);
        let mut map: HashMap<u32, CacheEntry<u32>> = HashMap::new();
        for i in 0..5_000u32 {
            cache_insert(&mut map, i, i, CacheMode::Lifetime, threshold);
        }
        assert!(
            map.len() <= threshold,
            "cache grew to {} past a threshold of {threshold}",
            map.len()
        );
        assert!(map.contains_key(&4_999), "newest entry must survive");
    }

    #[test]
    fn lifetime_mode_evicts_oldest_past_threshold() {
        let mut map: HashMap<u32, CacheEntry<u32>> = HashMap::new();
        for i in 0..200u32 {
            cache_insert(&mut map, i, i, CacheMode::Lifetime, EVICTION_THRESHOLD);
        }
        assert!(map.len() <= EVICTION_THRESHOLD);
        assert!(map.contains_key(&199), "newest entry must survive eviction");
    }
}
