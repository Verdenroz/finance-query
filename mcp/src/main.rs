use anyhow::Result;
use clap::Parser;
use finance_query_mcp::{metrics, tools::FinanceTools};
use finance_query_server::rate_limit::{RateLimitConfig, RateLimiterState, rate_limit_middleware};
use finance_query_server::{AppState, FeedHub, StreamHub, cache::Cache, graphql};
use std::net::SocketAddr;
use tracing::info;

#[derive(Parser)]
#[command(name = "fq-mcp", about = "finance-query MCP server")]
struct Cli {
    /// Transport mode: "stdio" (default, for local development) or "http" (for VPS deployment)
    #[arg(long, default_value = "stdio", env = "MCP_TRANSPORT")]
    transport: String,

    /// HTTP bind address (only used when transport=http)
    #[arg(long, default_value = "0.0.0.0:3000", env = "MCP_ADDR")]
    addr: String,

    /// Comma-separated `Host` header values to accept on the HTTP transport
    /// (DNS-rebinding protection). Loopback addresses are always allowed;
    /// public deployments must add their domain (e.g. "finance-query.com").
    #[arg(long, env = "MCP_ALLOWED_HOSTS", value_delimiter = ',')]
    allowed_hosts: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    // When run from workspace root (e.g. `cargo run -p finance-query-mcp`),
    // try the crate-local .env first, then fall back to the standard search.
    dotenvy::from_path("mcp/.env").ok();
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("fq_mcp=info".parse()?)
                .add_directive("rmcp=warn".parse()?),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();

    init_edgar();
    init_fred();
    // Both transports record tool metrics; only http exports them via /metrics.
    metrics::init();

    // Warm the offline translation model in the background so the first
    // tool call with a `lang` param doesn't pay the one-time load cost.
    #[cfg(feature = "translation-offline")]
    tokio::spawn(async {
        match finance_query::translation::preload().await {
            Ok(()) => info!("Offline translation model preloaded"),
            Err(e) => tracing::warn!("Translation model preload failed: {e}"),
        }
    });

    // MCP is stateless: never connect to Redis, always fetch fresh.
    let cache = Cache::new(None).await;
    let providers = finance_query_server::build_providers().await?;
    let state = AppState {
        cache,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers,
    };
    let schema = graphql::build_schema(state);
    let handler = FinanceTools::new(schema);

    match cli.transport.as_str() {
        "http" => start_http(cli.addr, cli.allowed_hosts, handler).await,
        _ => start_stdio(handler).await,
    }
}

async fn start_stdio(handler: FinanceTools) -> Result<()> {
    use rmcp::ServiceExt;

    info!("Starting MCP server (stdio transport)");
    let (stdin, stdout) = rmcp::transport::io::stdio();
    let service = handler.serve((stdin, stdout)).await?;
    service.waiting().await?;
    Ok(())
}

async fn start_http(
    addr: String,
    extra_allowed_hosts: Vec<String>,
    handler: FinanceTools,
) -> Result<()> {
    info!("Starting MCP server (HTTP transport) on {addr}");

    // rmcp defaults `allowed_hosts` to loopback only, rejecting any other
    // `Host` header as a DNS-rebinding protection. Behind a reverse proxy
    // (Caddy) the original public Host header is forwarded through, so the
    // public domain must be added explicitly or every request 403s.
    let mut allowed_hosts = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    allowed_hosts.extend(extra_allowed_hosts);
    if allowed_hosts.len() > 3 {
        info!(hosts = ?allowed_hosts, "HTTP transport allowed hosts configured");
    }

    let rate_limit = RateLimitConfig::from_env();
    info!(
        "Rate limiting enabled: {} requests/minute per IP",
        rate_limit.requests_per_minute
    );
    let router = http_router(handler, allowed_hosts, RateLimiterState::new(rate_limit));
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!("Listening on http://{addr}/");

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        tokio::signal::ctrl_c().await.unwrap_or_default();
    })
    .await?;

    Ok(())
}

fn http_router(
    handler: FinanceTools,
    allowed_hosts: Vec<String>,
    rate_limiter: RateLimiterState,
) -> axum::Router {
    use axum::{Router, middleware, routing::get};
    use rmcp::transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    };

    let service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        LocalSessionManager::default().into(),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_allowed_hosts(allowed_hosts),
    );

    let tools = Router::new()
        .fallback_service(service)
        .layer(middleware::from_fn_with_state(
            rate_limiter,
            rate_limit_middleware,
        ));
    Router::new()
        .route("/health", get(|| async { "ok" }))
        // Unauthenticated by design: Caddy blocks /mcp/metrics at the edge,
        // so this route is only reachable from inside the docker network.
        .route("/metrics", get(|| async { metrics::gather() }))
        .merge(tools)
}

fn init_edgar() {
    if let Ok(email) = std::env::var("EDGAR_EMAIL") {
        match finance_query::edgar::init_with(
            finance_query::edgar::EdgarOptions::new(email).app_name("finance-query-mcp"),
        ) {
            Ok(_) => info!("EDGAR client initialized"),
            Err(e) => tracing::warn!("Failed to initialize EDGAR client: {e}"),
        }
    } else {
        info!("EDGAR client not configured (set EDGAR_EMAIL to enable)");
    }
}

fn init_fred() {
    if let Ok(key) = std::env::var("FRED_API_KEY") {
        match finance_query::fred::init(key) {
            Ok(_) => info!("FRED client initialized"),
            Err(e) => tracing::warn!("Failed to initialize FRED client: {e}"),
        }
    } else {
        info!("FRED client not configured (set FRED_API_KEY to enable)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode};
    use finance_query::Providers;
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn router(requests_per_minute: u32) -> axum::Router {
        let state = AppState {
            cache: Cache::new(None).await,
            stream_hub: StreamHub::new(),
            feed_hub: FeedHub::new(),
            providers: Arc::new(Providers::builder().providers([]).build().await.unwrap()),
        };
        let limiter = RateLimiterState::new(RateLimitConfig {
            requests_per_minute,
            trust_forwarded_for: false,
        });
        http_router(
            FinanceTools::new(graphql::build_schema(state)),
            vec!["localhost".to_string()],
            limiter,
        )
    }

    fn get(path: &str) -> Request<Body> {
        let mut request = Request::get(path)
            .header("host", "localhost")
            .body(Body::empty())
            .unwrap();
        let peer: SocketAddr = "203.0.113.1:4000".parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        request
    }

    #[tokio::test]
    async fn mcp_requests_past_the_rate_limit_are_refused() {
        let router = router(1).await;
        let first = router.clone().oneshot(get("/mcp")).await.unwrap();
        assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
        let second = router.oneshot(get("/mcp")).await.unwrap();
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    }

    #[tokio::test]
    async fn health_and_metrics_are_not_rate_limited() {
        let router = router(1).await;
        for path in ["/health", "/health", "/metrics", "/metrics"] {
            let response = router.clone().oneshot(get(path)).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
        }
    }
}
