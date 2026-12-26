//! Prometheus metrics for monitoring server performance.
//!
//! Tracks request counts, latencies, cache performance, and WebSocket connections.

use lazy_static::lazy_static;
use prometheus::{
    Counter, CounterVec, Gauge, HistogramOpts, HistogramVec, Opts, Registry, TextEncoder,
};
use std::sync::Once;
use std::time::Instant;

static INIT: Once = Once::new();

lazy_static! {
    /// Global metrics registry
    pub static ref REGISTRY: Registry = Registry::new();

    // === HTTP Request Metrics ===

    /// Total HTTP requests by endpoint and status code
    pub static ref HTTP_REQUESTS_TOTAL: CounterVec = CounterVec::new(
        Opts::new("http_requests_total", "Total number of HTTP requests")
            .namespace("finance_query"),
        &["method", "endpoint", "status"]
    )
    .expect("Failed to create HTTP requests counter");

    /// HTTP request duration in seconds
    pub static ref HTTP_REQUEST_DURATION: HistogramVec = HistogramVec::new(
        HistogramOpts::new(
            "http_request_duration_seconds",
            "HTTP request latency in seconds"
        )
        .namespace("finance_query")
        .buckets(vec![0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]),
        &["method", "endpoint"]
    )
    .expect("Failed to create HTTP request duration histogram");

    /// Active HTTP requests currently being processed
    pub static ref HTTP_REQUESTS_IN_FLIGHT: Gauge = Gauge::with_opts(
        Opts::new(
            "http_requests_in_flight",
            "Number of HTTP requests currently being processed"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create in-flight requests gauge");

    // === Cache Metrics ===

    /// Cache hits
    pub static ref CACHE_HITS: Counter = Counter::with_opts(
        Opts::new("cache_hits_total", "Total number of cache hits")
            .namespace("finance_query")
    )
    .expect("Failed to create cache hits counter");

    /// Cache misses
    pub static ref CACHE_MISSES: Counter = Counter::with_opts(
        Opts::new("cache_misses_total", "Total number of cache misses")
            .namespace("finance_query")
    )
    .expect("Failed to create cache misses counter");

    /// Cache operation duration
    pub static ref CACHE_OPERATION_DURATION: HistogramVec = HistogramVec::new(
        HistogramOpts::new(
            "cache_operation_duration_seconds",
            "Cache operation duration in seconds"
        )
        .namespace("finance_query")
        .buckets(vec![0.0001, 0.0005, 0.001, 0.005, 0.01, 0.05, 0.1]),
        &["operation"]
    )
    .expect("Failed to create cache operation duration histogram");

    // === WebSocket Metrics ===

    /// Active WebSocket connections
    pub static ref WEBSOCKET_CONNECTIONS: Gauge = Gauge::with_opts(
        Opts::new(
            "websocket_connections_active",
            "Number of active WebSocket connections"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create WebSocket connections gauge");

    /// Total WebSocket messages sent
    pub static ref WEBSOCKET_MESSAGES_SENT: Counter = Counter::with_opts(
        Opts::new(
            "websocket_messages_sent_total",
            "Total number of WebSocket messages sent"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create WebSocket messages sent counter");

    /// Total WebSocket messages received
    pub static ref WEBSOCKET_MESSAGES_RECEIVED: Counter = Counter::with_opts(
        Opts::new(
            "websocket_messages_received_total",
            "Total number of WebSocket messages received"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create WebSocket messages received counter");

    /// WebSocket symbol subscriptions
    pub static ref WEBSOCKET_SYMBOLS_SUBSCRIBED: Gauge = Gauge::with_opts(
        Opts::new(
            "websocket_symbols_subscribed",
            "Symbol subscriptions held across all stream sockets"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create WebSocket symbols gauge");

    // === GraphQL Metrics ===

    /// GraphQL executions by source (`http` = POST /graphql, `rest_bridge` =
    /// REST handlers delegating through the in-process schema) and outcome
    pub static ref GRAPHQL_REQUESTS_TOTAL: CounterVec = CounterVec::new(
        Opts::new("graphql_requests_total", "Total number of GraphQL executions")
            .namespace("finance_query"),
        &["source", "status"]
    )
    .expect("Failed to create GraphQL requests counter");

    /// GraphQL execution duration in seconds
    pub static ref GRAPHQL_REQUEST_DURATION: HistogramVec = HistogramVec::new(
        HistogramOpts::new(
            "graphql_request_duration_seconds",
            "GraphQL execution latency in seconds"
        )
        .namespace("finance_query")
        .buckets(vec![0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]),
        &["source"]
    )
    .expect("Failed to create GraphQL request duration histogram");

    // === Cache Backend Metrics ===

    /// Whether the Redis cache backend is connected (1) or the server is
    /// running uncached (0); the fallback is otherwise silent without this.
    pub static ref CACHE_BACKEND_CONNECTED: Gauge = Gauge::with_opts(
        Opts::new(
            "cache_backend_connected",
            "1 when the Redis cache backend is connected, 0 when caching is disabled"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create cache backend gauge");

    /// Cache operation errors (Redis command failures, not misses)
    pub static ref CACHE_ERRORS: CounterVec = CounterVec::new(
        Opts::new("cache_errors_total", "Total number of cache operation errors")
            .namespace("finance_query"),
        &["operation"]
    )
    .expect("Failed to create cache errors counter");

    // === Streaming Hub Metrics ===

    /// Distinct symbols with an active upstream price-stream subscription
    pub static ref STREAM_SUBSCRIPTIONS_ACTIVE: Gauge = Gauge::with_opts(
        Opts::new(
            "stream_subscriptions_active",
            "Number of distinct symbols actively subscribed on the upstream price stream"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create stream subscriptions gauge");

    /// Distinct feed sources with an active upstream poll subscription
    pub static ref FEED_SUBSCRIPTIONS_ACTIVE: Gauge = Gauge::with_opts(
        Opts::new(
            "feed_subscriptions_active",
            "Number of distinct feed sources actively polled by the feed hub"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create feed subscriptions gauge");

    // === Error Metrics ===

    /// Total errors by type
    pub static ref ERRORS_TOTAL: CounterVec = CounterVec::new(
        Opts::new("errors_total", "Total number of errors by type")
            .namespace("finance_query"),
        &["error_type"]
    )
    .expect("Failed to create errors counter");

    // === Rate Limiting Metrics ===

    /// Total rate limit rejections
    pub static ref RATE_LIMIT_REJECTIONS: Counter = Counter::with_opts(
        Opts::new(
            "rate_limit_rejections_total",
            "Total number of requests rejected due to rate limiting"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create rate limit rejections counter");

    /// Total requests allowed through the rate limiter
    pub static ref RATE_LIMIT_ALLOWED: Counter = Counter::with_opts(
        Opts::new(
            "rate_limit_allowed_total",
            "Total number of requests allowed through the rate limiter"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create rate limit allowed counter");

    /// Configured rate limit quota (requests/minute), for usage-ratio queries
    pub static ref RATE_LIMIT_QUOTA_PER_MINUTE: Gauge = Gauge::with_opts(
        Opts::new(
            "rate_limit_quota_per_minute",
            "Configured rate limit quota in requests per minute"
        )
        .namespace("finance_query")
    )
    .expect("Failed to create rate limit quota gauge");

    // === GraphQL Limit Metrics ===

    /// Queries rejected for exceeding the complexity or depth limit
    pub static ref GRAPHQL_LIMIT_REJECTIONS: CounterVec = CounterVec::new(
        Opts::new(
            "graphql_limit_rejections_total",
            "Total GraphQL queries rejected for exceeding a complexity or depth limit"
        )
        .namespace("finance_query"),
        &["limit_type"]
    )
    .expect("Failed to create GraphQL limit rejections counter");
}

/// Initialize metrics registry
pub fn init() {
    INIT.call_once(|| {
        REGISTRY
            .register(Box::new(HTTP_REQUESTS_TOTAL.clone()))
            .expect("Failed to register HTTP_REQUESTS_TOTAL");
        REGISTRY
            .register(Box::new(HTTP_REQUEST_DURATION.clone()))
            .expect("Failed to register HTTP_REQUEST_DURATION");
        REGISTRY
            .register(Box::new(HTTP_REQUESTS_IN_FLIGHT.clone()))
            .expect("Failed to register HTTP_REQUESTS_IN_FLIGHT");
        REGISTRY
            .register(Box::new(CACHE_HITS.clone()))
            .expect("Failed to register CACHE_HITS");
        REGISTRY
            .register(Box::new(CACHE_MISSES.clone()))
            .expect("Failed to register CACHE_MISSES");
        REGISTRY
            .register(Box::new(CACHE_OPERATION_DURATION.clone()))
            .expect("Failed to register CACHE_OPERATION_DURATION");
        REGISTRY
            .register(Box::new(WEBSOCKET_CONNECTIONS.clone()))
            .expect("Failed to register WEBSOCKET_CONNECTIONS");
        REGISTRY
            .register(Box::new(WEBSOCKET_MESSAGES_SENT.clone()))
            .expect("Failed to register WEBSOCKET_MESSAGES_SENT");
        REGISTRY
            .register(Box::new(WEBSOCKET_MESSAGES_RECEIVED.clone()))
            .expect("Failed to register WEBSOCKET_MESSAGES_RECEIVED");
        REGISTRY
            .register(Box::new(WEBSOCKET_SYMBOLS_SUBSCRIBED.clone()))
            .expect("Failed to register WEBSOCKET_SYMBOLS_SUBSCRIBED");
        REGISTRY
            .register(Box::new(GRAPHQL_REQUESTS_TOTAL.clone()))
            .expect("Failed to register GRAPHQL_REQUESTS_TOTAL");
        REGISTRY
            .register(Box::new(GRAPHQL_REQUEST_DURATION.clone()))
            .expect("Failed to register GRAPHQL_REQUEST_DURATION");
        REGISTRY
            .register(Box::new(CACHE_BACKEND_CONNECTED.clone()))
            .expect("Failed to register CACHE_BACKEND_CONNECTED");
        REGISTRY
            .register(Box::new(CACHE_ERRORS.clone()))
            .expect("Failed to register CACHE_ERRORS");
        REGISTRY
            .register(Box::new(STREAM_SUBSCRIPTIONS_ACTIVE.clone()))
            .expect("Failed to register STREAM_SUBSCRIPTIONS_ACTIVE");
        REGISTRY
            .register(Box::new(FEED_SUBSCRIPTIONS_ACTIVE.clone()))
            .expect("Failed to register FEED_SUBSCRIPTIONS_ACTIVE");
        REGISTRY
            .register(Box::new(ERRORS_TOTAL.clone()))
            .expect("Failed to register ERRORS_TOTAL");
        REGISTRY
            .register(Box::new(RATE_LIMIT_REJECTIONS.clone()))
            .expect("Failed to register RATE_LIMIT_REJECTIONS");
        REGISTRY
            .register(Box::new(RATE_LIMIT_ALLOWED.clone()))
            .expect("Failed to register RATE_LIMIT_ALLOWED");
        REGISTRY
            .register(Box::new(RATE_LIMIT_QUOTA_PER_MINUTE.clone()))
            .expect("Failed to register RATE_LIMIT_QUOTA_PER_MINUTE");
        REGISTRY
            .register(Box::new(GRAPHQL_LIMIT_REJECTIONS.clone()))
            .expect("Failed to register GRAPHQL_LIMIT_REJECTIONS");

        tracing::info!("Prometheus metrics initialized");
    });
}

/// Gather and encode metrics in Prometheus text format
pub fn gather() -> String {
    use prometheus::Encoder;

    let encoder = TextEncoder::new();
    let metric_families = REGISTRY.gather();
    let mut buffer = Vec::new();

    encoder
        .encode(&metric_families, &mut buffer)
        .expect("Failed to encode metrics");

    String::from_utf8(buffer).expect("Failed to convert metrics to string")
}

/// Helper to track request timing
pub struct RequestTimer {
    start: Instant,
    method: String,
    endpoint: String,
}

impl RequestTimer {
    pub fn new(method: impl Into<String>, endpoint: impl Into<String>) -> Self {
        HTTP_REQUESTS_IN_FLIGHT.inc();
        Self {
            start: Instant::now(),
            method: method.into(),
            endpoint: endpoint.into(),
        }
    }

    pub fn observe(self, status: u16) {
        let duration = self.start.elapsed().as_secs_f64();

        HTTP_REQUEST_DURATION
            .with_label_values(&[&self.method, &self.endpoint])
            .observe(duration);

        HTTP_REQUESTS_TOTAL
            .with_label_values(&[&self.method, &self.endpoint, &status.to_string()])
            .inc();

        if status >= 500 {
            ERRORS_TOTAL.with_label_values(&["http_5xx"]).inc();
        }
    }
}

impl Drop for RequestTimer {
    fn drop(&mut self) {
        HTTP_REQUESTS_IN_FLIGHT.dec();
    }
}

/// Helper to track cache timing
pub struct CacheTimer {
    start: Instant,
    operation: String,
}

impl CacheTimer {
    pub fn new(operation: impl Into<String>) -> Self {
        Self {
            start: Instant::now(),
            operation: operation.into(),
        }
    }

    pub fn observe(self) {
        let duration = self.start.elapsed().as_secs_f64();
        CACHE_OPERATION_DURATION
            .with_label_values(&[&self.operation])
            .observe(duration);
    }
}

/// Helper to track GraphQL execution timing per source
pub struct GraphqlTimer {
    start: Instant,
    source: &'static str,
}

impl GraphqlTimer {
    pub fn new(source: &'static str) -> Self {
        Self {
            start: Instant::now(),
            source,
        }
    }

    pub fn observe(self, ok: bool) {
        let duration = self.start.elapsed().as_secs_f64();

        GRAPHQL_REQUEST_DURATION
            .with_label_values(&[self.source])
            .observe(duration);

        GRAPHQL_REQUESTS_TOTAL
            .with_label_values(&[self.source, if ok { "ok" } else { "error" }])
            .inc();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_metrics_initialization() {
        // Test that metrics can be initialized without panicking
        init();

        // Test that we can increment counters
        CACHE_HITS.inc();
        CACHE_MISSES.inc();

        // Test that we can observe histograms
        HTTP_REQUEST_DURATION
            .with_label_values(&["GET", "/v2/health"])
            .observe(0.001);
    }

    #[test]
    fn test_metrics_gathering() {
        init();

        // Generate some metrics data
        HTTP_REQUESTS_TOTAL
            .with_label_values(&["GET", "/v2/health", "200"])
            .inc();
        CACHE_HITS.inc();

        let output = gather();

        // Should contain metric names (with namespace prefix)
        assert!(output.contains("finance_query_http_requests_total"));
        assert!(output.contains("cache_hits_total"));
    }

    #[test]
    fn test_graphql_timer() {
        init();
        let timer = GraphqlTimer::new("http");
        timer.observe(true);
        let timer = GraphqlTimer::new("rest_bridge");
        timer.observe(false);

        let output = gather();
        assert!(output.contains("finance_query_graphql_requests_total"));
        assert!(output.contains("finance_query_graphql_request_duration_seconds"));
    }

    #[test]
    fn test_cache_and_hub_metrics() {
        init();
        CACHE_BACKEND_CONNECTED.set(1.0);
        CACHE_ERRORS.with_label_values(&["get"]).inc();
        STREAM_SUBSCRIPTIONS_ACTIVE.set(3.0);
        FEED_SUBSCRIPTIONS_ACTIVE.set(2.0);

        let output = gather();
        assert!(output.contains("finance_query_cache_backend_connected"));
        assert!(output.contains("finance_query_cache_errors_total"));
        assert!(output.contains("finance_query_stream_subscriptions_active"));
        assert!(output.contains("finance_query_feed_subscriptions_active"));
    }

    #[test]
    fn test_request_timer() {
        init();
        let timer = RequestTimer::new("GET", "/v2/test");
        timer.observe(200);

        // Verify in-flight gauge returned to baseline
        assert_eq!(HTTP_REQUESTS_IN_FLIGHT.get() as i64, 0);

        drop(RequestTimer::new("GET", "/v2/cancelled"));
        assert_eq!(HTTP_REQUESTS_IN_FLIGHT.get() as i64, 0);
    }
}
