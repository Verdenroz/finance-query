//! Domain-specific query handles: non-equity asset classes.
//!
//! These types are constructable only through `Providers`
//! factory methods. They share the same provider connections and configuration.
//!
//! Each handle maps to a [`Capability`](crate::Capability) and routes through
//! the multi-provider dispatch system, making multi-source aggregation
//! a first-class concept rather than an opt-in on Ticker/Tickers.

// ── Caching ─────────────────────────────────────────────────────────

use crate::error::Result;
use crate::utils::{CacheEntry, CacheMode, FetchGuards};
use std::collections::HashMap;
use tokio::sync::RwLock;

/// Per-handle response cache with request deduplication.
///
/// Keyed by a `String` so a handle can cache multiple variants (e.g. a
/// crypto coin priced in different `vs_currency` values); single-result
/// handles use the empty string. Caches for 60 seconds by default;
/// `.cache(ttl)` changes that window and `.no_cache()` disables it.
pub(crate) struct DomainCache<V> {
    mode: CacheMode,
    entries: RwLock<HashMap<String, CacheEntry<V>>>,
    guards: FetchGuards<String>,
}

impl<V: Clone> DomainCache<V> {
    pub(crate) fn new(mode: CacheMode) -> Self {
        Self {
            mode,
            entries: RwLock::new(HashMap::new()),
            guards: FetchGuards::default(),
        }
    }

    /// Return a fresh cached value for `key`, or run `f` to fetch it.
    /// Concurrent identical misses collapse to a single upstream call.
    pub(crate) async fn get_or_try<F, Fut>(&self, key: String, f: F) -> Result<V>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<V>>,
    {
        if !self.mode.enabled() {
            return f().await;
        }

        if let Some(entry) = self.entries.read().await.get(&key)
            && entry.is_fresh(self.mode)
        {
            return Ok(entry.value.clone());
        }

        self.guards
            .dedup(key.clone(), || async {
                if let Some(entry) = self.entries.read().await.get(&key)
                    && entry.is_fresh(self.mode)
                {
                    return Ok(entry.value.clone());
                }

                let value = f().await?;
                crate::utils::cache_insert(
                    &mut *self.entries.write().await,
                    key.clone(),
                    value.clone(),
                    self.mode,
                    crate::utils::EVICTION_THRESHOLD,
                );
                Ok(value)
            })
            .await
    }
}

// ── Macros ──────────────────────────────────────────────────────────

/// Generate a single-field domain handle struct with internal constructor,
/// a string accessor, and an optional response cache (`.cache(ttl)`).
/// Callers add fetch methods manually.
macro_rules! domain_handle {
    // Chartable variant: adds a `Chart` response cache read by `chart()`.
    // `extra:` declares further per-response caches for methods whose return
    // type differs from the handle's main one; `.cache(ttl)` covers them all.
    (
        $(#[$meta:meta])*
        pub struct $name:ident { $field:ident, $accessor:ident }
        cache: $val:ty, chart
        $(, extra: { $( $(#[$ecfg:meta])* $ecache:ident: $eval:ty ),+ $(,)? } )?
    ) => {
        $(#[$meta])*
        pub struct $name {
            $field: std::sync::Arc<str>,
            providers: std::sync::Arc<crate::providers::ProviderSet>,
            cache: crate::domains::DomainCache<$val>,
            chart_cache: crate::domains::DomainCache<crate::models::chart::Chart>,
            $($( $(#[$ecfg])* $ecache: crate::domains::DomainCache<$eval>, )+)?
        }

        impl $name {
            #[doc(hidden)]
            pub fn with_providers(
                $field: std::sync::Arc<str>,
                providers: std::sync::Arc<crate::providers::ProviderSet>,
            ) -> Self {
                Self {
                    $field,
                    providers,
                    cache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                    chart_cache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                    $($(
                        $(#[$ecfg])*
                        $ecache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                    )+)?
                }
            }

            /// Cache responses for `ttl` instead of the default 60 seconds,
            /// deduplicating concurrent identical requests.
            pub fn cache(mut self, ttl: std::time::Duration) -> Self {
                let mode = crate::utils::CacheMode::Ttl(ttl);
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                $($(
                    $(#[$ecfg])*
                    { self.$ecache = crate::domains::DomainCache::new(mode); }
                )+)?
                self
            }

            /// Cache responses for the handle's lifetime instead of the
            /// default 60 seconds.
            pub fn cache_forever(mut self) -> Self {
                let mode = crate::utils::CacheMode::Lifetime;
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                $($(
                    $(#[$ecfg])*
                    { self.$ecache = crate::domains::DomainCache::new(mode); }
                )+)?
                self
            }

            /// Disable caching: every call fetches fresh data.
            pub fn no_cache(mut self) -> Self {
                let mode = crate::utils::CacheMode::Off;
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                $($(
                    $(#[$ecfg])*
                    { self.$ecache = crate::domains::DomainCache::new(mode); }
                )+)?
                self
            }

            /// The handle's identifier string.
            pub fn $accessor(&self) -> &str {
                &self.$field
            }
        }
    };

    // Two-key chartable variant (e.g. forex pairs): two identifier fields
    // with their own accessors instead of one shared field/accessor.
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $(#[$meta1:meta])* $field1:ident, $accessor1:ident,
            $(#[$meta2:meta])* $field2:ident, $accessor2:ident $(,)?
        } cache: $val:ty, chart
    ) => {
        $(#[$meta])*
        pub struct $name {
            $field1: std::sync::Arc<str>,
            $field2: std::sync::Arc<str>,
            providers: std::sync::Arc<crate::providers::ProviderSet>,
            cache: crate::domains::DomainCache<$val>,
            chart_cache: crate::domains::DomainCache<crate::models::chart::Chart>,
        }

        impl $name {
            #[doc(hidden)]
            pub fn with_providers(
                $field1: std::sync::Arc<str>,
                $field2: std::sync::Arc<str>,
                providers: std::sync::Arc<crate::providers::ProviderSet>,
            ) -> Self {
                Self {
                    $field1,
                    $field2,
                    providers,
                    cache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                    chart_cache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                }
            }

            /// Cache responses for `ttl` instead of the default 60 seconds,
            /// deduplicating concurrent identical requests.
            pub fn cache(mut self, ttl: std::time::Duration) -> Self {
                let mode = crate::utils::CacheMode::Ttl(ttl);
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                self
            }

            /// Cache responses for the handle's lifetime instead of the
            /// default 60 seconds.
            pub fn cache_forever(mut self) -> Self {
                let mode = crate::utils::CacheMode::Lifetime;
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                self
            }

            /// Disable caching: every call fetches fresh data.
            pub fn no_cache(mut self) -> Self {
                let mode = crate::utils::CacheMode::Off;
                self.cache = crate::domains::DomainCache::new(mode);
                self.chart_cache = crate::domains::DomainCache::new(mode);
                self
            }

            $(#[$meta1])*
            pub fn $accessor1(&self) -> &str {
                &self.$field1
            }

            $(#[$meta2])*
            pub fn $accessor2(&self) -> &str {
                &self.$field2
            }
        }
    };

    // Non-chartable variant.
    ($(#[$meta:meta])* pub struct $name:ident { $field:ident, $accessor:ident } cache: $val:ty) => {
        $(#[$meta])*
        pub struct $name {
            $field: std::sync::Arc<str>,
            providers: std::sync::Arc<crate::providers::ProviderSet>,
            cache: crate::domains::DomainCache<$val>,
        }

        impl $name {
            #[doc(hidden)]
            pub fn with_providers(
                $field: std::sync::Arc<str>,
                providers: std::sync::Arc<crate::providers::ProviderSet>,
            ) -> Self {
                Self {
                    $field,
                    providers,
                    cache: crate::domains::DomainCache::new(crate::utils::CacheMode::default()),
                }
            }

            /// Cache responses for `ttl` instead of the default 60 seconds,
            /// deduplicating concurrent identical requests.
            pub fn cache(mut self, ttl: std::time::Duration) -> Self {
                self.cache = crate::domains::DomainCache::new(crate::utils::CacheMode::Ttl(ttl));
                self
            }

            /// Cache responses for the handle's lifetime instead of the
            /// default 60 seconds.
            pub fn cache_forever(mut self) -> Self {
                self.cache = crate::domains::DomainCache::new(crate::utils::CacheMode::Lifetime);
                self
            }

            /// Disable caching: every call fetches fresh data.
            pub fn no_cache(mut self) -> Self {
                self.cache = crate::domains::DomainCache::new(crate::utils::CacheMode::Off);
                self
            }

            /// The handle's identifier string.
            pub fn $accessor(&self) -> &str {
                &self.$field
            }
        }
    };

    // Market-wide variant: no identifier field, since these handles describe
    // the market rather than one instrument. Takes one or more named response
    // caches; `.cache(ttl)` / `.no_cache()` reset all of them together. `cfg:`
    // is a slot rather than a plain attribute because the gate has to reach the
    // generated `impl` block too, not just the struct.
    (
        $(#[$meta:meta])*
        pub struct $name:ident
        $(cfg: $cfg:meta,)?
        caches: { $($cache:ident : $val:ty),+ $(,)? }
    ) => {
        $(#[$meta])*
        $(#[cfg($cfg)])?
        pub struct $name {
            providers: std::sync::Arc<crate::providers::ProviderSet>,
            $($cache: crate::domains::DomainCache<$val>,)+
        }

        $(#[cfg($cfg)])?
        impl $name {
            #[doc(hidden)]
            pub fn with_providers(
                providers: std::sync::Arc<crate::providers::ProviderSet>,
            ) -> Self {
                Self {
                    providers,
                    $($cache: crate::domains::DomainCache::new(
                        crate::utils::CacheMode::default(),
                    ),)+
                }
            }

            /// Cache responses for `ttl` instead of the default 60 seconds,
            /// deduplicating concurrent identical requests.
            pub fn cache(mut self, ttl: std::time::Duration) -> Self {
                let mode = crate::utils::CacheMode::Ttl(ttl);
                $(self.$cache = crate::domains::DomainCache::new(mode);)+
                self
            }

            /// Cache responses for the handle's lifetime instead of the
            /// default 60 seconds.
            pub fn cache_forever(mut self) -> Self {
                let mode = crate::utils::CacheMode::Lifetime;
                $(self.$cache = crate::domains::DomainCache::new(mode);)+
                self
            }

            /// Disable caching: every call fetches fresh data.
            pub fn no_cache(mut self) -> Self {
                let mode = crate::utils::CacheMode::Off;
                $(self.$cache = crate::domains::DomainCache::new(mode);)+
                self
            }
        }
    };
}

/// Dispatch an uncached provider call. `$owned` names values cloned per
/// attempt (dispatch may try several providers); `$arg`s are the call's own
/// arguments and may borrow those clones.
macro_rules! dispatch_via {
    (
        $self:expr, $cap:ident, $acc:ident, $op:ident, $fetch:ident,
        [$($owned:ident),* $(,)?] $(, $arg:expr)* $(,)?
    ) => {{
        $self
            .providers
            .fetch(crate::providers::Capability::$cap, move |p| {
                $(let $owned = $owned.clone();)*
                let p = p.clone();
                async move {
                    p.$acc()
                        .ok_or_else(|| p.not_supported(crate::providers::Operation::$op))?
                        .$fetch($($arg),*)
                        .await
                }
            })
            .await
    }};
}

/// Fetch via the provider dispatch for a single symbol field, no extra args.
/// Routes through the handle's cache. Use inside a method body.
/// `$acc` is the `ProviderAdapter` capability accessor (e.g. `as_economic`)
/// and `$op` the [`Operation`](crate::providers::Operation) reported when a
/// routed provider lacks it.
macro_rules! fetch_via {
    ($self:expr, $field:ident, $cap:ident, $acc:ident, $op:ident, $fetch:ident, $ret:ty) => {
        fetch_via!(cache: cache, $self, $field, $cap, $acc, $op, $fetch, $ret)
    };
    (cache: $store:ident, $self:expr, $field:ident, $cap:ident, $acc:ident, $op:ident, $fetch:ident, $ret:ty) => {
        fetch_via!(@send $self.$field.clone(), $store, $self, $cap, $acc, $op, $fetch)
    };
    (symbol: $sym:expr, $self:expr, $cap:ident, $acc:ident, $op:ident, $fetch:ident) => {
        fetch_via!(@send std::sync::Arc::<str>::from($sym), cache, $self, $cap, $acc, $op, $fetch)
    };
    (@send $sym:expr, $store:ident, $self:expr, $cap:ident, $acc:ident, $op:ident, $fetch:ident) => {{
        let __sym = $sym;
        let __providers = std::sync::Arc::clone(&$self.providers);
        $self
            .$store
            .get_or_try(String::new(), move || async move {
                __providers
                    .fetch(crate::providers::Capability::$cap, move |p| {
                        let __s = __sym.clone();
                        let p = p.clone();
                        async move {
                            p.$acc()
                                .ok_or_else(|| p.not_supported(crate::providers::Operation::$op))?
                                .$fetch(&__s)
                                .await
                                .map_err(|e| e.with_symbol(&*__s))
                        }
                    })
                    .await
            })
            .await
    }};
}

/// Fetch via the provider dispatch for two identifiers (e.g. forex's
/// `from`/`to`), cached under the empty-string key. Use inside a method body.
macro_rules! fetch_via_two {
    ($self:expr, $a:expr, $b:expr, $cap:ident, $acc:ident, $op:ident, $fetch:ident) => {{
        let __a: std::sync::Arc<str> = $a.into();
        let __b: std::sync::Arc<str> = $b.into();
        let __providers = std::sync::Arc::clone(&$self.providers);
        $self
            .cache
            .get_or_try(String::new(), move || async move {
                __providers
                    .fetch(crate::providers::Capability::$cap, move |p| {
                        let __x = __a.clone();
                        let __y = __b.clone();
                        let p = p.clone();
                        async move {
                            p.$acc()
                                .ok_or_else(|| p.not_supported(crate::providers::Operation::$op))?
                                .$fetch(&__x, &__y)
                                .await
                        }
                    })
                    .await
            })
            .await
    }};
}

/// Fetch with one extra string argument (e.g. `vs_currency` for crypto),
/// keyed in the cache by that argument.
macro_rules! fetch_via_with {
    ($self:expr, $field:ident, $cap:ident, $acc:ident, $op:ident, $fetch:ident, $arg:expr, $ret:ty) => {{
        let __sym = $self.$field.clone();
        let __arg = ($arg).to_string();
        let __providers = std::sync::Arc::clone(&$self.providers);
        $self
            .cache
            .get_or_try(__arg.clone(), move || async move {
                __providers
                    .fetch(crate::providers::Capability::$cap, move |p| {
                        let __s = __sym.clone();
                        let __a = __arg.clone();
                        let p = p.clone();
                        async move {
                            p.$acc()
                                .ok_or_else(|| p.not_supported(crate::providers::Operation::$op))?
                                .$fetch(&__s, &__a)
                                .await
                                .map_err(|e| e.with_symbol(&*__s))
                        }
                    })
                    .await
            })
            .await
    }};
}

/// Fetch chart candles via the `CHART` capability, keyed by `(interval, range)`.
/// `$sym` is the chart-ready symbol expression for this asset class, and
/// `$instrument`, when given, the instrument type every chart of it carries.
macro_rules! fetch_chart_via {
    ($self:expr, $sym:expr, $interval:expr, $range:expr $(, $instrument:expr)?) => {{
        let __sym: String = $sym;
        let __interval = $interval;
        let __range = $range;
        let __providers = std::sync::Arc::clone(&$self.providers);
        let __key = format!("{}:{}:{}", __sym, __interval, __range);
        $self
            .chart_cache
            .get_or_try(__key, move || async move {
                __providers
                    .fetch(crate::providers::Capability::CHART, move |p| {
                        let __s = __sym.clone();
                        let p = p.clone();
                        async move {
                            p.as_chart()
                                .ok_or_else(|| p.not_supported(crate::providers::Operation::Chart))?
                                .fetch_chart(&__s, __interval, __range)
                                .await
                                .map_err(|e| e.with_symbol(&*__s))
                                .map(|mut chart| {
                                    chart.interval = Some(__interval);
                                    $(chart.meta.instrument_type = Some($instrument);)?
                                    chart
                                })
                        }
                    })
                    .await
            })
            .await
    }};
}

/// Generate `indicators()`, `indicator()`, and `risk()` for a chartable handle
/// whose `chart(interval, range)` takes no extra arguments. All three reuse the
/// cached `chart()`; `risk()` annualises with the handle's `$cal`
/// ([`TradingCalendar`](crate::risk::TradingCalendar)). Crypto is hand-written
/// (its `chart()` also takes a `vs_currency`).
macro_rules! impl_chartable_analytics {
    ($name:ident, $cal:expr) => {
        impl $name {
            /// Compute all technical indicators from this handle's chart data.
            #[cfg(feature = "indicators")]
            pub async fn indicators(
                &self,
                interval: crate::Interval,
                range: crate::TimeRange,
            ) -> crate::error::Result<crate::indicators::IndicatorsSummary> {
                let chart = self.chart(interval, range).await?;
                Ok(crate::indicators::summary::calculate_indicators(
                    &chart.candles,
                ))
            }

            /// Compute a single technical indicator from this handle's chart data.
            #[cfg(feature = "indicators")]
            pub async fn indicator(
                &self,
                indicator: crate::indicators::Indicator,
                interval: crate::Interval,
                range: crate::TimeRange,
            ) -> crate::error::Result<crate::indicators::IndicatorResult> {
                let chart = self.chart(interval, range).await?;
                Ok(crate::models::chart::compute::compute_indicator(
                    &indicator, &chart,
                )?)
            }

            /// Compute a risk summary (VaR, Sharpe/Sortino/Calmar, max drawdown)
            /// from this handle's chart data. Annualised with this asset class's
            /// trading calendar, so non-daily intervals scale correctly. `beta`
            /// is always `None` (no benchmark for non-equity handles).
            #[cfg(feature = "risk")]
            pub async fn risk(
                &self,
                interval: crate::Interval,
                range: crate::TimeRange,
            ) -> crate::error::Result<crate::risk::RiskSummary> {
                let chart = self.chart(interval, range).await?;
                Ok(crate::risk::compute_risk_summary_with_periods(
                    &chart.candles,
                    None,
                    crate::risk::periods_per_year(interval, $cal),
                ))
            }
        }
    };
}

// ── Modules ─────────────────────────────────────────────────────────

pub(crate) mod commodities;
pub(crate) mod crypto;
pub(crate) mod discovery;
pub(crate) mod economic;
pub(crate) mod filings;
pub(crate) mod forex;
pub(crate) mod futures;
pub(crate) mod indices;
pub(crate) mod market;
pub(crate) mod snapshot;

// ── Re-exports ──────────────────────────────────────────────────────

pub use commodities::Commodity;
pub use crypto::CryptoCoin;
pub use discovery::Discovery;
pub use economic::{EconomicCatalog, EconomicIndicator};
pub use filings::Filings;
pub use forex::ForexPair;
pub use futures::FuturesContract;
pub use indices::Index;
pub use market::Market;
pub use market::MarketCalendar;
pub use snapshot::Snapshot;

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FinanceError;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn err() -> FinanceError {
        FinanceError::no_provider_available(crate::providers::Capability::QUOTE, Vec::new())
    }

    #[tokio::test]
    async fn default_caches_across_calls() {
        let cache: DomainCache<u32> = DomainCache::new(CacheMode::default());
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let c = calls.clone();
            let v = cache
                .get_or_try(String::new(), move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok::<u32, FinanceError>(42)
                })
                .await
                .unwrap();
            assert_eq!(v, 42);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn off_fetches_every_call() {
        let cache: DomainCache<u32> = DomainCache::new(CacheMode::Off);
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let c = calls.clone();
            let v = cache
                .get_or_try(String::new(), move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok::<u32, FinanceError>(42)
                })
                .await
                .unwrap();
            assert_eq!(v, 42);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn ttl_caches_within_window() {
        let cache: DomainCache<u32> = DomainCache::new(CacheMode::Ttl(Duration::from_secs(60)));
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let c = calls.clone();
            let v = cache
                .get_or_try(String::new(), move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok::<u32, FinanceError>(7)
                })
                .await
                .unwrap();
            assert_eq!(v, 7);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn distinct_keys_cached_separately() {
        let cache: DomainCache<String> = DomainCache::new(CacheMode::Ttl(Duration::from_secs(60)));
        let calls = Arc::new(AtomicUsize::new(0));
        for key in ["usd", "eur", "usd", "eur"] {
            let c = calls.clone();
            let owned = key.to_string();
            let v = cache
                .get_or_try(key.to_string(), move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok::<String, FinanceError>(owned)
                })
                .await
                .unwrap();
            assert_eq!(v, key);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn errors_are_not_cached() {
        let cache: DomainCache<u32> = DomainCache::new(CacheMode::Ttl(Duration::from_secs(60)));
        let calls = Arc::new(AtomicUsize::new(0));

        let c = calls.clone();
        let first = cache
            .get_or_try(String::new(), move || async move {
                c.fetch_add(1, Ordering::SeqCst);
                Err::<u32, FinanceError>(err())
            })
            .await;
        assert!(first.is_err());

        let c = calls.clone();
        let second = cache
            .get_or_try(String::new(), move || async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok::<u32, FinanceError>(5)
            })
            .await
            .unwrap();
        assert_eq!(second, 5);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn concurrent_misses_dedup_to_one_fetch() {
        let cache: Arc<DomainCache<u32>> =
            Arc::new(DomainCache::new(CacheMode::Ttl(Duration::from_secs(60))));
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let cache = Arc::clone(&cache);
            let c = calls.clone();
            handles.push(tokio::spawn(async move {
                cache
                    .get_or_try(String::new(), move || async move {
                        c.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        Ok::<u32, FinanceError>(1)
                    })
                    .await
                    .unwrap()
            }));
        }
        for h in handles {
            assert_eq!(h.await.unwrap(), 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn failed_fetches_still_dedup_for_waiters() {
        // The guard entry is dropped on the error path too, but waiters have
        // already cloned the `Arc`. Removing it unconditionally would let a
        // waiter and a fresh arrival hold two different mutexes and fetch the
        // same key at once.
        let cache: Arc<DomainCache<u32>> =
            Arc::new(DomainCache::new(CacheMode::Ttl(Duration::from_secs(60))));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let overlap = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for i in 0..8 {
            let cache = Arc::clone(&cache);
            let in_flight = Arc::clone(&in_flight);
            let overlap = Arc::clone(&overlap);
            handles.push(tokio::spawn(async move {
                cache
                    .get_or_try("k".to_string(), move || async move {
                        if in_flight.fetch_add(1, Ordering::SeqCst) > 0 {
                            overlap.fetch_add(1, Ordering::SeqCst);
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        // Every attempt fails, so nothing is ever written to
                        // `entries` and each waiter runs its own fetch in turn.
                        Err::<u32, FinanceError>(FinanceError::Internal(format!("boom {i}")))
                    })
                    .await
            }));
        }
        for h in handles {
            assert!(h.await.unwrap().is_err());
        }
        assert_eq!(
            overlap.load(Ordering::SeqCst),
            0,
            "fetches for one key overlapped; the dedup guard was dropped too early"
        );
    }

    #[tokio::test]
    async fn entries_are_bounded_under_lifetime_caching() {
        // Nothing expires under `Lifetime`, so without an eviction sweep this map
        // grows without limit for a handle queried across many keys.
        let cache: DomainCache<u32> = DomainCache::new(CacheMode::Lifetime);
        for i in 0..500u32 {
            cache
                .get_or_try(i.to_string(), || async move { Ok::<u32, FinanceError>(i) })
                .await
                .unwrap();
        }
        let len = cache.entries.read().await.len();
        assert!(
            len <= crate::utils::EVICTION_THRESHOLD,
            "domain cache grew to {len} entries"
        );
    }

    #[tokio::test]
    async fn distinct_keys_do_not_serialize() {
        let cache: Arc<DomainCache<u32>> = Arc::new(DomainCache::new(CacheMode::default()));
        let mut handles = Vec::new();
        for k in ["a", "b", "c", "d"] {
            let cache = Arc::clone(&cache);
            handles.push(tokio::spawn(async move {
                cache
                    .get_or_try(k.to_string(), || async {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        Ok::<u32, FinanceError>(1)
                    })
                    .await
                    .unwrap()
            }));
        }
        let start = tokio::time::Instant::now();
        for h in handles {
            assert_eq!(h.await.unwrap(), 1);
        }
        assert!(
            start.elapsed() < Duration::from_millis(200),
            "four distinct keys took {:?}; they are serializing",
            start.elapsed()
        );
    }

    #[tokio::test]
    async fn symbol_handles_refuse_a_blank_symbol() {
        use crate::constants::{Interval, TimeRange};
        use crate::providers::mock::{CountingProvider, provider_set};

        for symbol in ["", "  ", ".", ".."] {
            let provider = CountingProvider::new();
            let providers = provider_set(Arc::clone(&provider));
            let commodity = super::commodities::Commodity::with_providers(
                symbol.into(),
                Arc::clone(&providers),
            );
            let futures = super::futures::FuturesContract::with_providers(
                symbol.into(),
                Arc::clone(&providers),
            );
            let index = super::indices::Index::with_providers(symbol.into(), providers);
            let (interval, range) = (Interval::OneDay, TimeRange::OneMonth);
            let results = [
                commodity.quote().await.map(|_| ()),
                commodity.chart(interval, range).await.map(|_| ()),
                futures.quote().await.map(|_| ()),
                futures.chart(interval, range).await.map(|_| ()),
                futures.commitments_of_traders(None).await.map(|_| ()),
                index.quote().await.map(|_| ()),
                index.chart(interval, range).await.map(|_| ()),
            ];
            for result in results {
                assert!(
                    matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "symbol"),
                    "{symbol:?}: {result:?}"
                );
            }
            assert_eq!(provider.charts(), 0, "{symbol:?}");
        }
    }

    #[tokio::test]
    async fn symbol_handles_send_the_trimmed_symbol() {
        use crate::constants::{Interval, TimeRange};
        use crate::providers::mock::{CountingProvider, provider_set};

        let providers = provider_set(CountingProvider::new());
        let commodity =
            super::commodities::Commodity::with_providers(" GC=F ".into(), Arc::clone(&providers));
        let pair = super::forex::ForexPair::with_providers(" EUR".into(), "USD ".into(), providers);
        let (interval, range) = (Interval::OneDay, TimeRange::OneMonth);

        assert_eq!(
            commodity.chart(interval, range).await.unwrap().symbol,
            "GC=F"
        );
        assert_eq!(
            pair.chart(interval, range).await.unwrap().symbol,
            "EURUSD=X"
        );
    }
}
