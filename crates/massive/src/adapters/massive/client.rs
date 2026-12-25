//! Massive API client with rate limiting and cursor-based pagination.

use std::sync::Arc;
use std::time::Duration;

use reqwest::header::HeaderMap;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
#[cfg(test)]
use serde_json::Value;
use tracing::debug;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::keyed::{
    bounded_body, http_client, is_auth_error, rate_limited, redact_key, transport_error,
};
use finance_query_base::support::rate_limiter::RateLimiter;

use super::models::PaginatedResponseDTO;

const PG_BASE: &str = "https://api.massive.com";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_BYTE_LIMIT: usize = 32 * 1024 * 1024;
const ERROR_BODY_BYTE_LIMIT: usize = 64 * 1024;
const MISSING_KEY: &str = "Massive API key invalid or missing. Call massive::init(key) first.";

/// A refusal naming the plan or entitlement comes from a valid key that lacks
/// access, such as minute bars older than the plan's history window.
fn refusal(message: String) -> FinanceError {
    let lower = message.to_ascii_lowercase();
    if lower.contains("entitled") || lower.contains("plan") {
        FinanceError::not_entitled(message).with_provider(Provider::Massive)
    } else {
        FinanceError::authentication_failed(message).with_provider(Provider::Massive)
    }
}

pub(crate) struct MassiveClientBuilder {
    api_key: String,
    timeout: Duration,
    base_url: Option<String>,
}

impl MassiveClientBuilder {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            timeout: DEFAULT_TIMEOUT,
            base_url: None,
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    #[cfg(test)]
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    pub(super) fn build_with_limiter(self, limiter: Arc<RateLimiter>) -> Result<MassiveClient> {
        let scoped = finance_query_base::support::keys::scoped_key("massive");
        let base_url = self
            .base_url
            .or_else(|| scoped.as_ref().and_then(|s| s.base_url.clone()))
            .unwrap_or_else(|| PG_BASE.to_string());
        let http = http_client(scoped.as_ref(), "massive", self.timeout)?;

        Ok(MassiveClient {
            api_key: self.api_key,
            http,
            limiter,
            base_url,
            timeout: self.timeout,
        })
    }
}

/// Massive API client. Constructed per-call via the module singleton.
pub(crate) struct MassiveClient {
    api_key: String,
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
    timeout: Duration,
}

impl MassiveClient {
    pub(super) fn page_url(
        &self,
        target: &str,
        path: &str,
        params: &[(&str, &str)],
        rule: PathRule,
    ) -> Result<reqwest::Url> {
        let invalid = || {
            FinanceError::invalid_parameter(
                "cursor",
                "invalid continuation origin, path or request options",
            )
        };
        let base = reqwest::Url::parse(&self.base_url).map_err(|_| invalid())?;
        let mut url = base.join(target).map_err(|_| invalid())?;
        let expected = base.join(path).map_err(|_| invalid())?;
        if url.origin() != base.origin()
            || !rule.allows(url.path(), expected.path())
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid());
        }
        let mut query = Vec::new();
        for (key, value) in url.query_pairs() {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "apikey" | "api_key" | "token" | "authorization"
            ) {
                continue;
            }
            if let Some((_, expected)) = params.iter().find(|(name, _)| *name == key) {
                if value != *expected {
                    return Err(invalid());
                }
            } else if key == "cursor" {
                query.push((key.into_owned(), value.into_owned()));
            } else {
                return Err(invalid());
            }
        }
        url.set_query(None);
        url.query_pairs_mut()
            .extend_pairs(query)
            .extend_pairs(params.iter().copied());
        Ok(url)
    }

    pub(super) async fn page<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        rule: PathRule,
        cursor: Option<&finance_query_base::PageCursor>,
    ) -> Result<(T, String)> {
        let url = self.page_url(
            cursor.map_or(path, finance_query_base::PageCursor::target),
            path,
            params,
            rule,
        )?;
        self.limiter.acquire().await;
        let response = self
            .http
            .get(url.clone())
            .query(&[("apiKey", self.api_key.as_str())])
            .send()
            .await
            .map_err(|e| self.map_transport_error(&e))?;
        let response = self.check_response(response).await?;
        let bytes =
            bounded_body(response, PAGE_BYTE_LIMIT, Provider::Massive, self.timeout).await?;
        let envelope: ErrorEnvelope = serde_json::from_slice(&bytes)
            .map_err(|_| FinanceError::response_structure("response", "invalid Massive page"))?;
        Self::check_error_envelope(&envelope, &self.api_key)?;
        if !matches!(envelope.status.as_deref(), Some("OK" | "DELAYED")) {
            return Err(FinanceError::response_structure(
                "status",
                "missing successful Massive page status",
            ));
        }
        let body = serde_json::from_slice(&bytes).map_err(|_| {
            FinanceError::response_structure("response", "invalid Massive page fields")
        })?;
        Ok((body, url.to_string()))
    }

    /// Every row of `path`, following `next_url` for at most `max_pages`
    /// pages. A longer listing is an error rather than a silently cut list.
    pub(super) async fn all_pages<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        max_pages: usize,
    ) -> Result<Vec<T>> {
        let mut rows = Vec::new();
        let mut cursor = None;
        for _ in 0..max_pages {
            let (page, current): (PaginatedResponseDTO<T>, _) = self
                .page(path, params, PathRule::Exact, cursor.as_ref())
                .await?;
            rows.extend(page.results.unwrap_or_default());
            cursor = self.continuation(page.next_url, path, params, PathRule::Exact, &current)?;
            if cursor.is_none() {
                return Ok(rows);
            }
        }
        Err(FinanceError::response_structure(
            "next_url",
            format!("{path} spans more than {max_pages} pages"),
        ))
    }

    pub(super) fn continuation(
        &self,
        next: Option<String>,
        path: &str,
        params: &[(&str, &str)],
        rule: PathRule,
        current: &str,
    ) -> Result<Option<finance_query_base::PageCursor>> {
        next.map(|target| {
            let target = self.page_url(&target, path, params, rule)?.to_string();
            if target == current || !rule.advances(&target, current) {
                return Err(FinanceError::response_structure(
                    "next_url",
                    "provider repeated its continuation",
                ));
            }
            Ok(finance_query_base::PageCursor::continuation(
                finance_query_base::Provider::Massive,
                target,
            ))
        })
        .transpose()
    }
    /// Plan refusals arrive as 401/403 with an explanatory body, so an
    /// authentication error keeps the provider's message, as does a 400.
    async fn check_response(&self, response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if !matches!(
            status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::BAD_REQUEST
        ) {
            Self::check_status(status, response.headers())?;
            return Ok(response);
        }
        let body = bounded_body(
            response,
            ERROR_BODY_BYTE_LIMIT,
            Provider::Massive,
            self.timeout,
        )
        .await
        .unwrap_or_default();
        let message = serde_json::from_slice::<ErrorEnvelope>(&body)
            .ok()
            .and_then(|env| env.text().map(|text| redact_key(text, &self.api_key)));
        Err(match (status, message) {
            (StatusCode::BAD_REQUEST, Some(message)) => {
                FinanceError::provider_error(Provider::Massive, message)
            }
            (StatusCode::BAD_REQUEST, None) => {
                FinanceError::external_api(400).with_provider(Provider::Massive)
            }
            (_, Some(message)) => refusal(message),
            (_, None) => FinanceError::authentication_failed(MISSING_KEY.to_string())
                .with_provider(Provider::Massive),
        })
    }

    fn check_status(status: StatusCode, headers: &HeaderMap) -> Result<()> {
        match status {
            StatusCode::OK => Ok(()),
            StatusCode::NOT_FOUND => Err(FinanceError::not_found("Resource not found on Massive")),
            StatusCode::TOO_MANY_REQUESTS => {
                Err(rate_limited(headers).with_provider(Provider::Massive))
            }
            s if s.is_server_error() => {
                Err(FinanceError::server(s.as_u16(), "Massive server error")
                    .with_provider(Provider::Massive))
            }
            s => Err(FinanceError::external_api(s.as_u16()).with_provider(Provider::Massive)),
        }
    }

    fn check_error_envelope(env: &ErrorEnvelope, api_key: &str) -> Result<()> {
        let Some(status) = env.status.as_deref() else {
            return Ok(());
        };
        if status != "ERROR" && status != "NOT_FOUND" && status != "NOT_AUTHORIZED" {
            return Ok(());
        }
        let Some(text) = env.text() else {
            return Err(match status {
                "NOT_FOUND" => FinanceError::not_found("Unknown error"),
                "NOT_AUTHORIZED" => refusal("Unknown error".to_string()),
                _ => FinanceError::external_api(400).with_provider(Provider::Massive),
            });
        };
        let msg = redact_key(text, api_key);
        if status == "NOT_FOUND" {
            return Err(FinanceError::not_found(msg));
        }
        let normalized = msg.to_ascii_lowercase();
        if status == "NOT_AUTHORIZED"
            || is_auth_error(&normalized)
            || normalized.contains("not authorized")
            || normalized.contains("not entitled")
            || normalized.contains("upgrade your plan")
        {
            return Err(refusal(msg));
        }
        Err(FinanceError::provider_error(Provider::Massive, msg))
    }

    /// Execute a GET request to a Massive REST path and return the raw response bytes.
    async fn get_bytes(&self, path: &str, params: &[(&str, &str)]) -> Result<impl AsRef<[u8]>> {
        self.limiter.acquire().await;

        let url = format!("{}{}", self.base_url, path);
        let mut query: Vec<(&str, &str)> = vec![("apiKey", &self.api_key)];
        query.extend_from_slice(params);

        debug!(target: log_target!(), "Massive request: {path}");
        let resp = self
            .http
            .get(&url)
            .query(&query)
            .send()
            .await
            .map_err(|error| self.map_transport_error(&error))?;
        let resp = self.check_response(resp).await?;
        let bytes = resp
            .bytes()
            .await
            .map_err(|error| self.map_transport_error(&error))?;
        if let Ok(env) = serde_json::from_slice::<ErrorEnvelope>(&bytes) {
            Self::check_error_envelope(&env, &self.api_key)?;
        }
        Ok(bytes)
    }

    fn map_transport_error(&self, error: &reqwest::Error) -> FinanceError {
        transport_error(Provider::Massive, self.timeout, error)
    }

    /// Execute a GET request to a Massive REST path and return raw JSON.
    #[cfg(test)]
    pub async fn get_raw(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        let bytes = self.get_bytes(path, params).await?;
        Ok(serde_json::from_slice(bytes.as_ref())?)
    }

    /// GET and deserialize into a `PaginatedResponseDTO<T>`, parsing the response bytes once.
    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<PaginatedResponseDTO<T>> {
        let bytes = self.get_bytes(path, params).await?;

        serde_json::from_slice(bytes.as_ref()).map_err(|e| {
            FinanceError::response_structure(
                "response",
                format!("Failed to deserialize Massive response: {e}"),
            )
        })
    }

    /// GET and deserialize directly into `T`, wrapping parse failures as
    /// `ResponseStructure { field, context: "Failed to parse {desc}: {e}" }`.
    pub async fn get_as<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        field: &str,
        desc: &str,
    ) -> Result<T> {
        let bytes = self.get_bytes(path, params).await?;

        serde_json::from_slice(bytes.as_ref()).map_err(|e| {
            FinanceError::response_structure(
                field.to_string(),
                format!("Failed to parse {desc}: {e}"),
            )
        })
    }
}

const DAY_MS: i64 = 86_400_000;

/// How far a continuation's path may differ from the request path.
#[derive(Clone, Copy)]
pub(super) enum PathRule {
    Exact,
    /// Aggregates advance their trailing `from`/`to` segments to bar timestamps.
    AggregateWindow,
}

impl PathRule {
    fn allows(self, actual: &str, expected: &str) -> bool {
        match self {
            Self::Exact => actual == expected,
            Self::AggregateWindow => {
                let (Some((prefix, from, to)), Some((want_prefix, want_from, want_to))) =
                    (aggregate_window(actual), aggregate_window(expected))
                else {
                    return false;
                };
                // Date bounds are UTC midnights but bars follow exchange time, which
                // can run into the next UTC day.
                let within = |bound| (want_from..want_to + 2 * DAY_MS).contains(&bound);
                prefix == want_prefix && within(from) && within(to)
            }
        }
    }

    fn advances(self, next: &str, current: &str) -> bool {
        let window = |url: &str| {
            reqwest::Url::parse(url)
                .ok()
                .and_then(|url| aggregate_window(url.path()).map(|(_, from, to)| (from, to)))
        };
        match self {
            Self::Exact => true,
            Self::AggregateWindow => matches!(
                (window(next), window(current)),
                (Some((from, to)), Some((current_from, current_to)))
                    if from >= current_from && to <= current_to
            ),
        }
    }
}

/// Splits `.../{from}/{to}` into the fixed prefix and the window in Unix milliseconds.
fn aggregate_window(path: &str) -> Option<(&str, i64, i64)> {
    let (rest, to) = path.rsplit_once('/')?;
    let (prefix, from) = rest.rsplit_once('/')?;
    Some((prefix, window_bound(from)?, window_bound(to)?))
}

fn window_bound(segment: &str) -> Option<i64> {
    if !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_digit()) {
        return segment.parse().ok();
    }
    let date = chrono::NaiveDate::parse_from_str(segment, "%Y-%m-%d").ok()?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis())
}

/// Cheap-to-parse subset of a Massive response used to detect the
/// `status: "ERROR" | "NOT_FOUND"` envelope without touching the full body.
#[derive(Deserialize)]
struct ErrorEnvelope {
    status: Option<String>,
    /// Typed as `Value`, not `String`: Massive has been seen returning a
    /// structured `error`, and a strict type would fail the envelope parse and
    /// skip the status check entirely, turning an error body into a success.
    error: Option<serde_json::Value>,
    message: Option<serde_json::Value>,
}

impl ErrorEnvelope {
    fn text(&self) -> Option<&str> {
        self.error
            .as_ref()
            .and_then(|v| v.as_str())
            .or_else(|| self.message.as_ref().and_then(|v| v.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::rate_limiter::RateLimiter;

    #[test]
    fn error_envelope_maps_bodies_to_errors() {
        /// What `check_error_envelope` is expected to produce for a body.
        enum Want {
            Ok,
            NotFound(&'static str),
            Provider(&'static str),
            External,
            Auth,
            NotEntitled,
        }

        let cases = [
            (
                r#"{"status":"ERROR","error":"bad request"}"#,
                Want::Provider("bad request"),
            ),
            (
                r#"{"status":"ERROR","message":"bad request msg"}"#,
                Want::Provider("bad request msg"),
            ),
            (r#"{"status":"ERROR"}"#, Want::External),
            (
                r#"{"status":"NOT_FOUND","error":"no ticker found"}"#,
                Want::NotFound("no ticker found"),
            ),
            (r#"{"status":"NOT_FOUND"}"#, Want::NotFound("Unknown error")),
            (r#"{"status":"ERROR","error":{"code":1}}"#, Want::External),
            (
                r#"{"status":"NOT_FOUND","error":{"code":2}}"#,
                Want::NotFound("Unknown error"),
            ),
            (
                r#"{"status":"ERROR","error":"API Key was not provided"}"#,
                Want::Auth,
            ),
            (
                r#"{"status":"ERROR","error":"You are not entitled to this data. Please upgrade your plan"}"#,
                Want::NotEntitled,
            ),
            (
                r#"{"status":"NOT_AUTHORIZED","message":"plan restriction"}"#,
                Want::NotEntitled,
            ),
            (r#"{"status":"NOT_AUTHORIZED"}"#, Want::Auth),
            (r#"{"status":"OK"}"#, Want::Ok),
            (r#"[{"ticker":"AAPL"}]"#, Want::Ok),
            (r#"{}"#, Want::Ok),
        ];

        for (body, want) in cases {
            let checked = match serde_json::from_slice::<ErrorEnvelope>(body.as_bytes()) {
                Ok(env) => MassiveClient::check_error_envelope(&env, "test-key"),
                Err(_) => Ok(()),
            };
            match (want, checked) {
                (Want::Ok, Ok(())) => {}
                (
                    Want::NotFound(ctx),
                    Err(FinanceError::SymbolNotFound {
                        symbol, context, ..
                    }),
                ) => {
                    assert_eq!(symbol, None, "body {body}");
                    assert_eq!(context, ctx, "body {body}");
                }
                (
                    Want::Provider(ctx),
                    Err(FinanceError::Provider {
                        provider, context, ..
                    }),
                ) => {
                    assert_eq!(provider, Provider::Massive, "body {body}");
                    assert_eq!(context, ctx, "body {body}");
                }
                (
                    Want::External,
                    Err(FinanceError::ExternalApi {
                        provider, status, ..
                    }),
                ) => {
                    assert_eq!(provider, Some(Provider::Massive), "body {body}");
                    assert_eq!(status, 400, "body {body}");
                }
                (Want::Auth, Err(FinanceError::AuthenticationFailed { .. })) => {}
                (Want::NotEntitled, Err(FinanceError::NotEntitled { .. })) => {}
                (_, got) => panic!("body {body}: unexpected {got:?}"),
            }
        }
    }

    #[test]
    fn aggregate_continuations_may_only_narrow_the_requested_window() {
        let path = "/v2/aggs/ticker/AAPL/range/1/day/2020-01-02/2020-01-10";
        let rule = PathRule::AggregateWindow;
        let url = |from: &str, to: &str| {
            format!("https://api.massive.com/v2/aggs/ticker/AAPL/range/1/day/{from}/{to}")
        };
        assert!(rule.allows(
            "/v2/aggs/ticker/AAPL/range/1/day/1578114000000/2020-01-10",
            path
        ));
        assert!(rule.allows(
            "/v2/aggs/ticker/AAPL/range/1/day/2020-01-02/1578459600000",
            path
        ));
        assert!(!rule.allows(
            "/v2/aggs/ticker/AAPL/range/1/day/1577836800000/2020-01-10",
            path
        ));
        assert!(!rule.allows(
            "/v2/aggs/ticker/AAPL/range/1/day/2020-01-02/2020-01-31",
            path
        ));
        assert!(!rule.allows(
            "/v2/aggs/ticker/MSFT/range/1/day/1578114000000/2020-01-10",
            path
        ));
        assert!(!PathRule::Exact.allows(
            "/v2/aggs/ticker/AAPL/range/1/day/1578114000000/2020-01-10",
            path
        ));

        let current = url("1578114000000", "2020-01-10");
        assert!(rule.advances(&url("1578286800000", "2020-01-10"), &current));
        assert!(!rule.advances(&url("2020-01-02", "2020-01-10"), &current));
        let descending = url("2020-01-02", "1578459600000");
        assert!(rule.advances(&url("2020-01-02", "1578373200000"), &descending));
        assert!(!rule.advances(&url("2020-01-02", "2020-01-10"), &descending));
    }

    fn client(api_key: &str, base_url: &str) -> MassiveClient {
        MassiveClientBuilder::new(api_key)
            .base_url(base_url)
            .timeout(Duration::from_secs(5))
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap()
    }

    #[tokio::test]
    async fn http_403_maps_to_authentication_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v2/aggs/ticker/AAPL/prev")
            .match_query(mockito::Matcher::UrlEncoded(
                "apiKey".into(),
                "test-key".into(),
            ))
            .with_status(403)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"ERROR","error":"API Key is invalid"}"#)
            .create_async()
            .await;

        let err = client("test-key", &server.url())
            .get_raw("/v2/aggs/ticker/AAPL/prev", &[])
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::AuthenticationFailed { .. }));
    }

    #[tokio::test]
    async fn auth_errors_keep_the_provider_message_without_the_key() {
        let mut server = mockito::Server::new_async().await;
        let plan = r#"{"status":"NOT_AUTHORIZED","message":"You are not entitled to this data. Please upgrade your plan"}"#;
        let echoed = r#"{"status":"ERROR","error":"API Key test-key is invalid"}"#;
        for (path, status, body) in [
            ("/plan", 403, plan),
            ("/echo", 401, echoed),
            ("/empty", 401, ""),
        ] {
            server
                .mock("GET", path)
                .match_query(mockito::Matcher::Any)
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
        }
        let client = client("test-key", &server.url());
        let context = |path: &'static str| {
            let client = &client;
            async move {
                match client.get_raw(path, &[]).await.unwrap_err() {
                    FinanceError::AuthenticationFailed { context, .. }
                    | FinanceError::NotEntitled { context, .. } => context,
                    other => panic!("{path}: unexpected {other:?}"),
                }
            }
        };
        assert!(context("/plan").await.contains("not entitled"));
        assert_eq!(context("/echo").await, "API Key [redacted] is invalid");
        assert_eq!(context("/empty").await, MISSING_KEY);
    }

    #[tokio::test]
    async fn http_errors_map_by_status_and_keep_the_message() {
        let mut server = mockito::Server::new_async().await;
        let bodies = [
            (
                "/bad-key",
                401,
                r#"{"status":"ERROR","request_id":"a1","error":"Unknown API Key"}"#,
            ),
            (
                "/plan-401",
                401,
                r#"{"status":"ERROR","request_id":"a2","error":"Your plan doesn't include this data. Upgrade your plan at https://massive.com/pricing"}"#,
            ),
            (
                "/plan-403",
                403,
                r#"{"status":"NOT_AUTHORIZED","request_id":"a3","message":"You are not entitled to this data. Please upgrade your plan at https://massive.com/pricing"}"#,
            ),
            (
                "/rate",
                429,
                r#"{"status":"ERROR","request_id":"a4","error":"You've exceeded the maximum requests per minute, please wait or upgrade your subscription to continue. https://massive.com/pricing"}"#,
            ),
            (
                "/bad-request",
                400,
                r#"{"status":"ERROR","request_id":"a5","error":"Could not parse the time parameter: 'from'"}"#,
            ),
        ];
        for (path, status, body) in bodies {
            server
                .mock("GET", path)
                .match_query(mockito::Matcher::Any)
                .with_status(status)
                .with_body(body)
                .create_async()
                .await;
        }
        let client = client("test-key", &server.url());
        let err = |path: &'static str| {
            let client = &client;
            async move { client.get_raw(path, &[]).await.unwrap_err() }
        };

        assert!(matches!(
            err("/bad-key").await,
            FinanceError::AuthenticationFailed { context, .. } if context == "Unknown API Key"
        ));
        assert!(matches!(
            err("/plan-401").await,
            FinanceError::NotEntitled { .. }
        ));
        assert!(matches!(
            err("/plan-403").await,
            FinanceError::NotEntitled { context, .. } if context.contains("not entitled")
        ));
        assert!(matches!(
            err("/rate").await,
            FinanceError::RateLimited {
                provider: Some(Provider::Massive),
                ..
            }
        ));
        assert!(matches!(
            err("/bad-request").await,
            FinanceError::Provider { provider: Provider::Massive, context, .. }
                if context == "Could not parse the time parameter: 'from'"
        ));
    }

    #[tokio::test]
    async fn errors_never_render_the_api_key() {
        const KEY: &str = "SUPERSECRETKEY123";

        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/v3/reference/tickers")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"status":"NOT_AUTHORIZED","message":"API Key {KEY} is not entitled"}}"#
            ))
            .create_async()
            .await;

        let echoed = client(KEY, &server.url())
            .get_raw("/v3/reference/tickers", &[])
            .await
            .unwrap_err();
        let unreachable = client(KEY, "http://127.0.0.1:1")
            .get_raw("/v3/reference/tickers", &[])
            .await
            .unwrap_err();

        for err in [echoed, unreachable] {
            assert!(!format!("{err}").contains(KEY), "{err}");
            assert!(!format!("{err:?}").contains(KEY), "{err:?}");
        }
    }
}
