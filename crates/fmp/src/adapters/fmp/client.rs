//! Financial Modeling Prep API client with rate limiting.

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

const FMP_BASE: &str = "https://financialmodelingprep.com";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// "Limit Reach" means the plan's daily request allowance is spent.
const DAILY_LIMIT_RESET: Duration = Duration::from_secs(24 * 60 * 60);

pub(crate) struct FmpClientBuilder {
    api_key: String,
    timeout: Duration,
    base_url: Option<String>,
}

impl FmpClientBuilder {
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

    pub(super) fn build_with_limiter(self, limiter: Arc<RateLimiter>) -> Result<FmpClient> {
        let scoped = finance_query_base::support::keys::scoped_key("fmp");
        let base_url = self
            .base_url
            .or_else(|| scoped.as_ref().and_then(|s| s.base_url.clone()))
            .unwrap_or_else(|| FMP_BASE.to_string());
        let http = http_client(scoped.as_ref(), "fmp", self.timeout)?;

        Ok(FmpClient {
            api_key: self.api_key,
            http,
            limiter,
            timeout: self.timeout,
            base_url,
        })
    }
}

/// Bounds for one response whose size depends on the account's data.
#[derive(Clone, Copy)]
pub(crate) struct ResponseLimits {
    pub(crate) bytes: usize,
    /// Floor for this request's timeout, for endpoints that are slow whatever
    /// the configured timeout; a longer configured timeout still applies.
    pub(crate) min_timeout: Option<Duration>,
}

impl ResponseLimits {
    pub(crate) const fn bytes(bytes: usize) -> Self {
        Self {
            bytes,
            min_timeout: None,
        }
    }

    pub(crate) const fn slow(bytes: usize, min_timeout: Duration) -> Self {
        Self {
            bytes,
            min_timeout: Some(min_timeout),
        }
    }
}

/// Financial Modeling Prep API client. Constructed per-call via the module singleton.
pub(crate) struct FmpClient {
    api_key: String,
    http: Client,
    limiter: Arc<RateLimiter>,
    timeout: Duration,
    base_url: String,
}

impl FmpClient {
    /// The error a response stands for, if any. FMP reports some errors as a
    /// `{"Error Message": ...}` body at HTTP 200.
    fn response_error(
        status: StatusCode,
        headers: &HeaderMap,
        message: Option<String>,
    ) -> Option<FinanceError> {
        if let Some(err) = message.as_deref().and_then(Self::message_error) {
            return Some(err);
        }
        let err = match status {
            StatusCode::OK => FinanceError::invalid_parameter("request", message?),
            StatusCode::UNAUTHORIZED => FinanceError::authentication_failed(
                "FMP API key invalid or missing. Call fmp::init(key) first.",
            )
            .with_provider(Provider::Fmp),
            StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN => {
                FinanceError::not_entitled(message.unwrap_or_else(|| {
                    format!("FMP plan does not include this endpoint (HTTP {status})")
                }))
                .with_provider(Provider::Fmp)
            }
            StatusCode::NOT_FOUND => FinanceError::not_found("Resource not found on FMP"),
            StatusCode::TOO_MANY_REQUESTS => rate_limited(headers).with_provider(Provider::Fmp),
            s if s.is_server_error() => {
                FinanceError::server(s.as_u16(), "FMP server error").with_provider(Provider::Fmp)
            }
            s => FinanceError::external_api(s.as_u16()).with_provider(Provider::Fmp),
        };
        Some(err)
    }

    /// Errors FMP names in its message whatever the HTTP status.
    fn message_error(message: &str) -> Option<FinanceError> {
        let lower = message.to_ascii_lowercase();
        if lower.contains("limit reach") {
            return Some(
                FinanceError::rate_limited(Some(DAILY_LIMIT_RESET)).with_provider(Provider::Fmp),
            );
        }
        is_auth_error(&lower)
            .then(|| FinanceError::authentication_failed(message).with_provider(Provider::Fmp))
    }

    fn error_message(bytes: &[u8], api_key: &str) -> Option<String> {
        serde_json::from_slice::<ErrorEnvelope>(bytes)
            .ok()?
            .error_message
            .map(|msg| redact_key(&msg, api_key))
    }

    /// Execute a GET request to an FMP REST path and return the raw response bytes.
    pub(super) async fn get_bytes(
        &self,
        path: &str,
        params: &[(&str, &str)],
        limits: Option<ResponseLimits>,
    ) -> Result<Vec<u8>> {
        self.limiter.acquire().await;

        let url = format!("{}{}", self.base_url, path);
        let mut query: Vec<(&str, &str)> = vec![("apikey", &self.api_key)];
        query.extend_from_slice(params);
        let timeout = limits
            .and_then(|l| l.min_timeout)
            .map_or(self.timeout, |min| min.max(self.timeout));

        debug!(target: log_target!(), "FMP request: {path}");
        let resp = self
            .http
            .get(&url)
            .query(&query)
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| transport_error(Provider::Fmp, timeout, &error))?;
        let status = resp.status();
        let headers = resp.headers().clone();

        let bytes = match limits {
            Some(limits) => bounded_body(resp, limits.bytes, Provider::Fmp, timeout).await?,
            None => resp
                .bytes()
                .await
                .map_err(|error| transport_error(Provider::Fmp, timeout, &error))?
                .to_vec(),
        };
        let message = Self::error_message(&bytes, &self.api_key);
        match Self::response_error(status, &headers, message) {
            Some(err) => Err(err),
            None => Ok(bytes),
        }
    }

    /// Execute a GET request to an FMP REST path and return raw JSON.
    #[cfg(test)]
    pub(crate) async fn get_raw(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        let bytes = self.get_bytes(path, params, None).await?;
        Ok(serde_json::from_slice(bytes.as_ref())?)
    }

    /// GET and deserialize into `T` directly, parsing the response bytes once.
    pub async fn get<T: DeserializeOwned>(&self, path: &str, params: &[(&str, &str)]) -> Result<T> {
        self.get_limited(path, params, None).await
    }

    /// [`get`](Self::get) with per-call response [`ResponseLimits`].
    pub(crate) async fn get_limited<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        limits: Option<ResponseLimits>,
    ) -> Result<T> {
        async {
            let bytes = self.get_bytes(path, params, limits).await?;
            serde_json::from_slice::<T>(bytes.as_ref()).map_err(|e| {
                FinanceError::response_structure(
                    "response",
                    format!(
                        "Failed to deserialize FMP response: {}",
                        redact_key(&e.to_string(), &self.api_key)
                    ),
                )
            })
        }
        .await
        .map_err(|error| error.with_provider(Provider::Fmp))
    }
}

/// Cheap-to-parse subset of an FMP response used to detect the
/// `{"Error Message": "..."}` envelope without touching the full body.
#[derive(Deserialize)]
struct ErrorEnvelope {
    #[serde(rename = "Error Message")]
    error_message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_malformed_response_names_fmp() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .match_query(mockito::Matcher::Any)
            .with_body("not json")
            .create_async()
            .await;
        let error = crate::adapters::fmp::build_test_client(&server.url())
            .unwrap()
            .get::<Vec<u32>>("/stable/analyst-estimates", &[])
            .await
            .unwrap_err();
        assert_eq!(error.provider(), Some(Provider::Fmp));
    }

    #[tokio::test]
    async fn slow_limits_extend_the_configured_timeout() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/stock-list")
            .match_query(mockito::Matcher::Any)
            .with_chunked_body(|w| {
                std::thread::sleep(Duration::from_millis(600));
                std::io::Write::write_all(w, b"[]")
            })
            .expect(2)
            .create_async()
            .await;
        let client = FmpClientBuilder::new("test-key")
            .base_url(server.url())
            .timeout(Duration::from_millis(200))
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap();

        let plain = client
            .get_limited::<Vec<Value>>("/stable/stock-list", &[], Some(ResponseLimits::bytes(64)))
            .await;
        assert!(matches!(
            plain,
            Err(FinanceError::Timeout { timeout, .. }) if timeout == Duration::from_millis(200)
        ));

        let slow = ResponseLimits::slow(64, Duration::from_secs(5));
        let rows = client
            .get_limited::<Vec<Value>>("/stable/stock-list", &[], Some(slow))
            .await
            .unwrap();
        assert!(rows.is_empty());
    }

    fn classify(status: u16, body: &str) -> Option<FinanceError> {
        FmpClient::response_error(
            StatusCode::from_u16(status).unwrap(),
            &HeaderMap::new(),
            FmpClient::error_message(body.as_bytes(), "test-key"),
        )
    }

    #[test]
    fn error_envelope_maps_bodies_to_errors() {
        // `{"Error Message": <str>}` at HTTP 200 is FMP's error shape; anything
        // else (including a top-level array) must pass through untouched.
        let cases: [(&str, Option<&str>); 4] = [
            (r#"{"Error Message":""}"#, Some("")),
            (r#"[{"symbol":"AAPL"}]"#, None),
            (r#"{}"#, None),
            (r#"{"Error Message":null}"#, None),
        ];
        for (body, expected) in cases {
            match (expected, classify(200, body)) {
                (None, None) => {}
                (Some(msg), Some(FinanceError::InvalidParameter { param, reason, .. })) => {
                    assert_eq!(param, "request", "body {body}");
                    assert_eq!(reason, msg, "body {body}");
                }
                (e, got) => panic!("body {body}: expected {e:?}, got {got:?}"),
            }
        }

        assert!(matches!(
            classify(200, INVALID_KEY),
            Some(FinanceError::AuthenticationFailed { .. })
        ));
    }

    const INVALID_KEY: &str = r#"{"Error Message":"Invalid API KEY. Feel free to create a Free API Key or visit https://site.financialmodelingprep.com/faqs?search=why-is-my-api-key-invalid for more information."}"#;
    const LIMIT_REACH: &str = r#"{"Error Message":"Limit Reach . Please upgrade your plan or visit our documentation for more details at https://site.financialmodelingprep.com/"}"#;
    const RESTRICTED: &str = r#"{"Error Message":"Restricted Endpoint: This endpoint is not available under your current subscription please visit our subscription page to upgrade your plan at https://site.financialmodelingprep.com/pricing-plans"}"#;

    #[test]
    fn limit_reach_is_a_daily_rate_limit_at_any_status() {
        for status in [200, 429] {
            match classify(status, LIMIT_REACH) {
                Some(FinanceError::RateLimited {
                    provider,
                    retry_after,
                    ..
                }) => {
                    assert_eq!(provider, Some(Provider::Fmp));
                    assert_eq!(retry_after, Some(Duration::from_secs(86_400)));
                }
                other => panic!("HTTP {status}: {other:?}"),
            }
        }
    }

    #[test]
    fn plan_restrictions_are_not_entitled() {
        for status in [402, 403] {
            assert!(
                matches!(
                    classify(status, RESTRICTED),
                    Some(FinanceError::NotEntitled { provider: Some(Provider::Fmp), ref context, .. })
                        if context.starts_with("Restricted Endpoint")
                ),
                "HTTP {status}"
            );
        }
        assert!(matches!(
            classify(402, ""),
            Some(FinanceError::NotEntitled { .. })
        ));
    }

    #[test]
    fn rejected_keys_are_authentication_failures() {
        for status in [401, 403] {
            assert!(
                matches!(
                    classify(status, INVALID_KEY),
                    Some(FinanceError::AuthenticationFailed { .. })
                ),
                "HTTP {status}"
            );
        }
        assert!(matches!(
            classify(401, ""),
            Some(FinanceError::AuthenticationFailed { .. })
        ));
    }

    fn client(api_key: &str, base_url: &str) -> FmpClient {
        FmpClientBuilder::new(api_key)
            .base_url(base_url)
            .timeout(Duration::from_secs(5))
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap()
    }

    #[tokio::test]
    async fn http_401_maps_to_authentication_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/quote")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("apikey".into(), "test-key".into()),
                mockito::Matcher::UrlEncoded("symbol".into(), "AAPL".into()),
            ]))
            .with_status(401)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Error Message":"Invalid API KEY"}"#)
            .create_async()
            .await;

        let err = client("test-key", &server.url())
            .get_raw("/stable/quote", &[("symbol", "AAPL")])
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::AuthenticationFailed { .. }));
    }

    #[tokio::test]
    async fn errors_never_render_the_api_key() {
        const KEY: &str = "SUPERSECRETKEY123";

        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/stable/quote")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"Error Message":"Invalid API KEY {KEY} supplied"}}"#
            ))
            .create_async()
            .await;

        let echoed = client(KEY, &server.url())
            .get_raw("/stable/quote", &[])
            .await
            .unwrap_err();
        let unreachable = client(KEY, "http://127.0.0.1:1")
            .get_raw("/stable/quote", &[])
            .await
            .unwrap_err();

        for err in [echoed, unreachable] {
            assert!(!format!("{err}").contains(KEY), "{err}");
            assert!(!format!("{err:?}").contains(KEY), "{err:?}");
        }
    }
}
