//! Per-IP rate limiting middleware.
//!
//! Keys a continuously-refilling token bucket on the client address, so one
//! abusive client can't starve everyone else's shared
//! `RATE_LIMIT_PER_MINUTE` budget. By default the client is the TCP peer and
//! `X-Forwarded-For` is ignored, since callers control that header and can
//! spoof it to evade or misattribute limiting.
//!
//! Behind a reverse proxy the peer is always the proxy, so every client would
//! share one bucket. Setting `RATE_LIMIT_TRUST_FORWARDED_FOR=true` (or `1`)
//! keys on the rightmost `X-Forwarded-For` entry instead: the address the
//! trusted proxy itself observed, while entries to its left are
//! client-supplied. A missing or unparsable header falls back to the peer.
//! Only enable it when every request arrives through such a proxy, otherwise
//! callers can pick their own bucket. Buckets live in a bounded map: entries
//! idle past `IDLE_EVICTION` are swept once the map hits
//! `MAX_TRACKED_CLIENTS`, so long-running processes don't accumulate
//! unbounded per-IP state.
//!
//! Hand-rolled rather than a general-purpose crate: the only capability
//! this needs is a keyed, continuously-refilling counter, which a `Mutex`
//! around a small `HashMap` covers in a few dozen lines, at none of the
//! transitive dependency weight (jitter, jemalloc-style CPU timing) a
//! multi-tenant rate-limiting library carries for capabilities this
//! middleware never exercises.

use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, State},
    http::{HeaderMap, Request, StatusCode},
    middleware::Next,
    response::IntoResponse,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::warn;

/// Upper bound on tracked per-IP buckets before idle entries are swept.
const MAX_TRACKED_CLIENTS: usize = 10_000;

/// A bucket idle longer than this is a sweep candidate once at capacity.
const IDLE_EVICTION: Duration = Duration::from_secs(600);

/// Rate limit configuration
#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    /// Requests per minute, applied independently per client IP.
    pub requests_per_minute: u32,
    /// Key on the rightmost `X-Forwarded-For` entry instead of the TCP peer.
    /// Only safe behind a proxy that appends the address it observed.
    pub trust_forwarded_for: bool,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            // Default: 60 requests per minute per IP (1 req/sec)
            requests_per_minute: 60,
            trust_forwarded_for: false,
        }
    }
}

impl RateLimitConfig {
    /// Create configuration from environment variables
    pub fn from_env() -> Self {
        let requests_per_minute = std::env::var("RATE_LIMIT_PER_MINUTE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60);
        let trust_forwarded_for = std::env::var("RATE_LIMIT_TRUST_FORWARDED_FOR")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1"));

        Self {
            requests_per_minute,
            trust_forwarded_for,
        }
    }
}

/// Continuously-refilling token bucket: capacity and refill rate are both
/// derived from `requests_per_minute`, so a bucket allows an initial burst
/// up to that count and then admits one request every `60s / count`.
struct TokenBucket {
    capacity: f64,
    refill_per_sec: f64,
    tokens: f64,
    last_refill: Instant,
}

impl TokenBucket {
    fn new(requests_per_minute: u32) -> Self {
        let capacity = requests_per_minute.max(1) as f64;
        Self {
            capacity,
            refill_per_sec: capacity / 60.0,
            tokens: capacity,
            last_refill: Instant::now(),
        }
    }

    /// Attempt to consume one token. `Ok` on success; `Err(retry_after)` on
    /// failure, with the wait time until the next token would be available.
    fn check(&mut self) -> Result<(), Duration> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        self.last_refill = now;

        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            let deficit = 1.0 - self.tokens;
            Err(Duration::from_secs_f64(deficit / self.refill_per_sec))
        }
    }
}

/// One client's bucket plus its slot in the recency index, for eviction.
struct ClientBucket {
    bucket: TokenBucket,
    last_seen: Instant,
    seq: u64,
}

/// Bounded map of per-IP token buckets, sharing one `requests_per_minute` quota.
///
/// `by_recency` orders clients by last touch, so eviction under the global
/// lock pops from the front instead of scanning every tracked client.
struct PerIpLimiter {
    clients: HashMap<IpAddr, ClientBucket>,
    by_recency: BTreeMap<(Instant, u64), IpAddr>,
    next_seq: u64,
    requests_per_minute: u32,
    max_clients: usize,
}

impl PerIpLimiter {
    fn new(requests_per_minute: u32) -> Self {
        Self::with_capacity(requests_per_minute, MAX_TRACKED_CLIENTS)
    }

    fn with_capacity(requests_per_minute: u32, max_clients: usize) -> Self {
        Self {
            clients: HashMap::new(),
            by_recency: BTreeMap::new(),
            next_seq: 0,
            requests_per_minute,
            max_clients,
        }
    }

    fn check(&mut self, ip: IpAddr) -> Result<(), Duration> {
        let now = Instant::now();

        // Only a brand-new client can grow the map past capacity.
        if !self.clients.contains_key(&ip) && self.clients.len() >= self.max_clients {
            self.make_room(now);
        }

        let seq = self.next_seq;
        self.next_seq += 1;
        let requests_per_minute = self.requests_per_minute;
        let client = self.clients.entry(ip).or_insert_with(|| ClientBucket {
            bucket: TokenBucket::new(requests_per_minute),
            last_seen: now,
            seq,
        });
        self.by_recency.remove(&(client.last_seen, client.seq));
        client.last_seen = now;
        client.seq = seq;
        self.by_recency.insert((now, seq), ip);
        client.bucket.check()
    }

    fn make_room(&mut self, now: Instant) {
        while let Some(entry) = self.by_recency.first_entry()
            && now.duration_since(entry.key().0) >= IDLE_EVICTION
        {
            self.clients.remove(&entry.remove());
        }

        // Sustained load with every tracked client still active: the idle
        // sweep freed nothing, so evict the least-recently-seen entry
        // rather than let the map grow past the cap.
        if self.clients.len() >= self.max_clients
            && let Some((_, oldest)) = self.by_recency.pop_first()
        {
            self.clients.remove(&oldest);
        }
    }

    #[cfg(test)]
    fn insert(&mut self, ip: IpAddr, last_seen: Instant) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.clients.insert(
            ip,
            ClientBucket {
                bucket: TokenBucket::new(self.requests_per_minute),
                last_seen,
                seq,
            },
        );
        self.by_recency.insert((last_seen, seq), ip);
    }
}

/// Shared rate limiter state
#[derive(Clone)]
pub struct RateLimiterState {
    limiter: Arc<Mutex<PerIpLimiter>>,
    open_sockets: Arc<Mutex<HashMap<IpAddr, usize>>>,
    trust_forwarded_for: bool,
}

impl RateLimiterState {
    /// Create a new rate limiter with the given configuration
    pub fn new(config: RateLimitConfig) -> Self {
        crate::metrics::RATE_LIMIT_QUOTA_PER_MINUTE.set(config.requests_per_minute as f64);

        Self {
            limiter: Arc::new(Mutex::new(PerIpLimiter::new(config.requests_per_minute))),
            open_sockets: Arc::default(),
            trust_forwarded_for: config.trust_forwarded_for,
        }
    }

    /// The address to rate-limit this request under.
    fn client_ip(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        if self.trust_forwarded_for
            && let Some(ip) = rightmost_forwarded_for(headers)
        {
            return bucket_key(ip);
        }
        bucket_key(peer.ip())
    }

    fn check(&self, ip: IpAddr) -> Result<(), Duration> {
        self.limiter
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .check(ip)
    }
}

/// Error text for a request or command refused by the rate limit.
pub const RATE_LIMITED: &str = "Rate limit exceeded";

/// Charge a command sent on an open socket to `quota`, when the upgrade
/// request carried one.
pub fn charge_command(quota: Option<&ClientQuota>) -> Result<(), String> {
    match quota.map(ClientQuota::charge) {
        Some(Err(_)) => Err(RATE_LIMITED.to_string()),
        _ => Ok(()),
    }
}

/// The bucket a request was admitted under, left in the request's extensions
/// so a long-lived connection can charge later work to the same client.
#[derive(Clone)]
pub struct ClientQuota {
    limiter: RateLimiterState,
    ip: IpAddr,
}

impl ClientQuota {
    /// Count one more open socket for this client, or `None` when it already
    /// holds `max`.
    pub fn open_socket(&self, max: usize) -> Option<SocketPermit> {
        let open_sockets = &self.limiter.open_sockets;
        let mut open = open_sockets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = open.entry(self.ip).or_insert(0);
        if *count >= max {
            return None;
        }
        *count += 1;
        Some(SocketPermit {
            open_sockets: Arc::clone(open_sockets),
            ip: self.ip,
        })
    }

    /// Take one token from the client's bucket; `Err` holds the wait until
    /// the next one.
    pub fn charge(&self) -> Result<(), Duration> {
        let result = self.limiter.check(self.ip);
        match result {
            Ok(()) => crate::metrics::RATE_LIMIT_ALLOWED.inc(),
            Err(_) => crate::metrics::RATE_LIMIT_REJECTIONS.inc(),
        }
        result
    }
}

/// One open WebSocket counted against its client; released on drop.
pub struct SocketPermit {
    open_sockets: Arc<Mutex<HashMap<IpAddr, usize>>>,
    ip: IpAddr,
}

impl Drop for SocketPermit {
    fn drop(&mut self) {
        let mut open = self
            .open_sockets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = open.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
impl ClientQuota {
    /// A quota of one request per minute, already spent.
    pub(crate) fn spent() -> Self {
        let quota = Self {
            limiter: RateLimiterState::new(RateLimitConfig {
                requests_per_minute: 1,
                trust_forwarded_for: false,
            }),
            ip: IpAddr::from(std::net::Ipv4Addr::LOCALHOST),
        };
        let _ = quota.charge();
        quota
    }
}

/// Entry points for `benches/soothfast_services.rs`; not a stable API.
#[doc(hidden)]
pub mod bench_hooks {
    use super::PerIpLimiter;
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A limiter at capacity with `clients` tracked addresses.
    pub struct FullLimiter {
        limiter: Mutex<PerIpLimiter>,
        next_new_ip: AtomicU32,
    }

    impl FullLimiter {
        pub fn new(clients: u32) -> Self {
            let mut limiter = PerIpLimiter::with_capacity(60, clients as usize);
            for i in 0..clients {
                let _ = limiter.check(IpAddr::from(Ipv4Addr::from(i)));
            }
            Self {
                limiter: Mutex::new(limiter),
                next_new_ip: AtomicU32::new(clients),
            }
        }

        /// Check an address the table already tracks.
        pub fn check_seen(&self) -> bool {
            self.check(IpAddr::from(Ipv4Addr::from(0)))
        }

        /// Check an address the table has not seen, evicting another entry.
        pub fn check_new(&self) -> bool {
            let next = self.next_new_ip.fetch_add(1, Ordering::Relaxed);
            self.check(IpAddr::from(Ipv4Addr::from(next)))
        }

        fn check(&self, ip: IpAddr) -> bool {
            self.limiter.lock().unwrap().check(ip).is_ok()
        }
    }
}

/// IPv6 clients are keyed by their /64, the smallest block a host is
/// usually assigned, so rotating addresses within it shares one bucket.
fn bucket_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(v6.to_bits() & !u128::from(u64::MAX))),
        v4 => v4,
    }
}

/// Whole seconds until `wait` has passed, never less than one.
pub(crate) fn retry_after_seconds(wait: Duration) -> u64 {
    (wait.as_secs() + u64::from(wait.subsec_nanos() > 0)).max(1)
}

fn rightmost_forwarded_for(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()?
        .to_str()
        .ok()?
        .rsplit(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// Rate limit error body, returned with HTTP 429. The `Retry-After` header
/// and `retryAfterSeconds` are present when the wait is known.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitError {
    /// Always "Rate limit exceeded".
    pub error: String,
    /// HTTP status code, duplicated in the body (always 429).
    pub status: u16,
    /// Human-readable message.
    pub message: String,
    /// Seconds until the next request would be admitted, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
}

/// Rate limiting middleware
///
/// Applies `RATE_LIMIT_PER_MINUTE` independently per client IP (see the module
/// docs for how the client is identified behind a proxy). Requires the
/// server to be served via `into_make_service_with_connect_info::<SocketAddr>()`
/// so `ConnectInfo` is available.
pub async fn rate_limit_middleware(
    State(limiter): State<RateLimiterState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request<Body>,
    next: Next,
) -> impl IntoResponse {
    let quota = ClientQuota {
        ip: limiter.client_ip(peer, request.headers()),
        limiter,
    };
    match quota.charge() {
        Ok(()) => {
            request.extensions_mut().insert(quota);
            next.run(request).await.into_response()
        }
        Err(retry_after) => {
            let retry_after = retry_after_seconds(retry_after);

            warn!("Rate limit exceeded (retry after {} seconds)", retry_after);

            let error_response = RateLimitError {
                error: RATE_LIMITED.to_string(),
                status: StatusCode::TOO_MANY_REQUESTS.as_u16(),
                message: format!(
                    "Too many requests. Please retry after {} seconds.",
                    retry_after
                ),
                retry_after_seconds: Some(retry_after),
            };

            (
                StatusCode::TOO_MANY_REQUESTS,
                [
                    ("Retry-After", retry_after.to_string()),
                    ("Content-Type", "application/json".to_string()),
                ],
                Json(error_response),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rate_limit_config_default() {
        let config = RateLimitConfig::default();
        assert_eq!(config.requests_per_minute, 60);
    }

    #[test]
    fn test_rate_limiter_creation() {
        let config = RateLimitConfig {
            requests_per_minute: 100,
            ..Default::default()
        };
        let state = RateLimiterState::new(config);
        let ip: IpAddr = "127.0.0.1".parse().unwrap();

        // Verify we can check rate limits
        assert!(state.check(ip).is_ok());
    }

    #[test]
    fn different_ips_get_independent_buckets() {
        let config = RateLimitConfig {
            requests_per_minute: 1,
            ..Default::default()
        };
        let state = RateLimiterState::new(config);
        let a: IpAddr = "10.0.0.1".parse().unwrap();
        let b: IpAddr = "10.0.0.2".parse().unwrap();

        // Exhaust `a`'s single-token budget; `b` is untouched by it.
        assert!(state.check(a).is_ok());
        assert!(state.check(a).is_err());
        assert!(state.check(b).is_ok());
    }

    fn state(trust_forwarded_for: bool) -> RateLimiterState {
        RateLimiterState::new(RateLimitConfig {
            requests_per_minute: 1,
            trust_forwarded_for,
        })
    }

    fn headers(xff: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", xff.parse().unwrap());
        h
    }

    fn peer() -> SocketAddr {
        "172.18.0.2:4000".parse().unwrap()
    }

    #[test]
    fn default_ignores_forwarded_for() {
        let ip = state(false).client_ip(peer(), &headers("203.0.113.9"));
        assert_eq!(ip, peer().ip());
    }

    #[test]
    fn trusted_uses_rightmost_entry() {
        let ip = state(true).client_ip(peer(), &headers("6.6.6.6, 198.51.100.7, 203.0.113.9"));
        assert_eq!(ip, "203.0.113.9".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn trusted_falls_back_to_peer_without_usable_header() {
        let s = state(true);
        assert_eq!(s.client_ip(peer(), &HeaderMap::new()), peer().ip());
        assert_eq!(s.client_ip(peer(), &headers("garbage")), peer().ip());
        assert_eq!(s.client_ip(peer(), &headers("1.2.3.4, nope")), peer().ip());
    }

    #[test]
    fn ipv6_clients_share_a_bucket_per_64() {
        let s = state(false);
        let peer = |ip: &str| SocketAddr::new(ip.parse().unwrap(), 4000);
        let a = s.client_ip(peer("2001:db8:1:2::1"), &HeaderMap::new());
        let b = s.client_ip(peer("2001:db8:1:2:ffff::9"), &HeaderMap::new());
        let other = s.client_ip(peer("2001:db8:1:3::1"), &HeaderMap::new());
        assert_eq!(a, b);
        assert!(s.check(a).is_ok());
        assert!(s.check(b).is_err());
        assert!(s.check(other).is_ok());
    }

    #[test]
    fn ipv4_mapped_clients_keep_their_ipv4_bucket() {
        let s = state(false);
        let mapped = SocketAddr::new("::ffff:203.0.113.9".parse().unwrap(), 4000);
        let ip = s.client_ip(mapped, &HeaderMap::new());
        assert_eq!(ip, "203.0.113.9".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn retry_after_rounds_up_to_whole_seconds() {
        assert_eq!(retry_after_seconds(Duration::from_millis(1200)), 2);
        assert_eq!(retry_after_seconds(Duration::from_secs(3)), 3);
        assert_eq!(retry_after_seconds(Duration::from_millis(10)), 1);
    }

    #[test]
    fn forwarded_clients_get_independent_buckets() {
        let s = state(true);
        let a = s.client_ip(peer(), &headers("203.0.113.1"));
        let b = s.client_ip(peer(), &headers("203.0.113.2"));
        assert!(s.check(a).is_ok());
        assert!(s.check(a).is_err());
        assert!(s.check(b).is_ok());
    }

    #[test]
    fn same_ip_shares_one_bucket_across_calls() {
        let config = RateLimitConfig {
            requests_per_minute: 2,
            ..Default::default()
        };
        let state = RateLimiterState::new(config);
        let ip: IpAddr = "10.0.0.3".parse().unwrap();

        assert!(state.check(ip).is_ok());
        assert!(state.check(ip).is_ok());
        assert!(state.check(ip).is_err());
    }

    #[test]
    fn evicts_idle_entries_once_at_capacity() {
        let mut limiter = PerIpLimiter::new(10);
        let stale = Instant::now() - IDLE_EVICTION - Duration::from_secs(1);
        for i in 0..MAX_TRACKED_CLIENTS as u32 {
            limiter.insert(IpAddr::from(std::net::Ipv4Addr::from(i)), stale);
        }
        assert_eq!(limiter.clients.len(), MAX_TRACKED_CLIENTS);

        let fresh: IpAddr = "203.0.113.1".parse().unwrap();
        assert!(limiter.check(fresh).is_ok());

        // Every stale entry was swept, leaving only the new arrival.
        assert_eq!(limiter.clients.len(), 1);
    }

    #[test]
    fn evicts_lru_entry_when_all_tracked_clients_are_still_active() {
        let mut limiter = PerIpLimiter::new(10);
        let now = Instant::now();
        // Every entry is fresh (well inside IDLE_EVICTION), so the idle sweep
        // frees nothing: the least-recently-seen one must still be evicted.
        // Staggered by milliseconds (not seconds) so even the oldest entry
        // stays well under the 600s IDLE_EVICTION threshold.
        for i in 0..MAX_TRACKED_CLIENTS as u32 {
            limiter.insert(
                IpAddr::from(std::net::Ipv4Addr::from(i)),
                now - Duration::from_millis(i as u64),
            );
        }
        let lru_ip = IpAddr::from(std::net::Ipv4Addr::from(MAX_TRACKED_CLIENTS as u32 - 1));
        assert_eq!(limiter.clients.len(), MAX_TRACKED_CLIENTS);

        let fresh: IpAddr = "203.0.113.1".parse().unwrap();
        assert!(limiter.check(fresh).is_ok());

        // The map never grows past capacity, even with no idle entries to sweep.
        assert_eq!(limiter.clients.len(), MAX_TRACKED_CLIENTS);
        assert!(!limiter.clients.contains_key(&lru_ip));
        assert!(limiter.clients.contains_key(&fresh));
    }

    #[test]
    fn recently_checked_client_survives_eviction() {
        let mut limiter = PerIpLimiter::with_capacity(10, 2);
        let a: IpAddr = "10.0.0.1".parse().unwrap();
        let b: IpAddr = "10.0.0.2".parse().unwrap();
        let c: IpAddr = "10.0.0.3".parse().unwrap();
        limiter.check(a).unwrap();
        limiter.check(b).unwrap();
        limiter.check(a).unwrap();
        limiter.check(c).unwrap();

        assert!(limiter.clients.contains_key(&a));
        assert!(!limiter.clients.contains_key(&b));
        assert_eq!(limiter.by_recency.len(), limiter.clients.len());
    }

    #[test]
    fn allows_burst_up_to_capacity() {
        let mut bucket = TokenBucket::new(5);
        for _ in 0..5 {
            assert!(bucket.check().is_ok());
        }
        assert!(bucket.check().is_err());
    }

    #[test]
    fn denies_beyond_capacity_with_retry_after() {
        let mut bucket = TokenBucket::new(1);
        assert!(bucket.check().is_ok());
        let err = bucket.check().unwrap_err();
        // At 1 request/minute, the next token is ~60s away.
        assert!(err.as_secs_f64() > 50.0 && err.as_secs_f64() <= 60.0);
    }

    #[test]
    fn refills_over_time() {
        let mut bucket = TokenBucket::new(60); // 1 token/sec
        for _ in 0..60 {
            assert!(bucket.check().is_ok());
        }
        assert!(bucket.check().is_err());

        // Simulate elapsed time by rewinding last_refill instead of sleeping.
        bucket.last_refill = Instant::now() - Duration::from_secs(1);
        assert!(bucket.check().is_ok());
    }
}
