//! Alpha Vantage API client with rate limiting.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::Value;
use tracing::debug;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::keyed::{
    http_client, is_auth_error, redact_key, transport_error,
};
use finance_query_base::support::rate_limiter::RateLimiter;

const AV_ORIGIN: &str = "https://www.alphavantage.co";
const AV_PATH: &str = "/query";

pub(crate) struct AlphaVantageClientBuilder {
    api_key: String,
    timeout: Duration,
    base_url: Option<String>,
}

impl AlphaVantageClientBuilder {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            timeout: Duration::from_secs(30),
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

    pub(super) fn build_with_limiter(
        self,
        limiter: Arc<RateLimiter>,
    ) -> Result<AlphaVantageClient> {
        let scoped = finance_query_base::support::keys::scoped_key("alphavantage");
        let http = http_client(scoped.as_ref(), "alphavantage", self.timeout)?;

        let base_url = self.base_url.unwrap_or_else(|| {
            let origin = scoped
                .and_then(|scoped| scoped.base_url)
                .unwrap_or_else(|| AV_ORIGIN.to_string());
            format!("{origin}{AV_PATH}")
        });

        Ok(AlphaVantageClient {
            api_key: self.api_key,
            http,
            limiter,
            timeout: self.timeout,
            base_url,
        })
    }
}

/// Alpha Vantage API client. Constructed per-call via the module singleton.
pub(crate) struct AlphaVantageClient {
    api_key: String,
    http: Client,
    limiter: Arc<RateLimiter>,
    timeout: Duration,
    base_url: String,
}

impl AlphaVantageClient {
    /// Alpha Vantage answers an unknown `symbol` with the same "Error Message"
    /// as an unknown function, so a request naming a symbol blames the symbol.
    fn check_error_payload(json: &Value, api_key: &str, symbol: Option<&str>) -> Result<()> {
        if let Some(error_msg) = json.get("Error Message").and_then(|v| v.as_str()) {
            let error_msg = redact_key(error_msg, api_key);
            if is_auth_error(&error_msg.to_ascii_lowercase()) {
                return Err(FinanceError::authentication_failed(error_msg)
                    .with_provider(Provider::AlphaVantage));
            }
            return Err(match symbol {
                Some(symbol) => FinanceError::symbol_not_found(symbol, error_msg),
                None => FinanceError::invalid_parameter("function", error_msg),
            });
        }
        if let Some(message) = json.get("message").and_then(|v| v.as_str())
            && message.contains("premium endpoint")
        {
            return Err(FinanceError::not_entitled(redact_key(message, api_key))
                .with_provider(Provider::AlphaVantage));
        }
        let note = json.get("Note").and_then(|v| v.as_str());
        let info = json.get("Information").and_then(|v| v.as_str());
        for text in note.into_iter().chain(info) {
            // The burst notice also quotes the daily allowance, so it is matched first.
            if ["per second", "per minute", "call frequency"]
                .iter()
                .any(|marker| text.contains(marker))
            {
                return Err(FinanceError::rate_limited(Some(Duration::from_secs(60)))
                    .with_provider(Provider::AlphaVantage));
            }
            // Alpha Vantage does not document when the daily allowance resets.
            if text.contains("per day") {
                return Err(
                    FinanceError::rate_limited(Some(Duration::from_secs(86_400)))
                        .with_provider(Provider::AlphaVantage),
                );
            }
        }
        if let Some(info) = info {
            if info.contains("rate limit") {
                return Err(FinanceError::rate_limited(Some(Duration::from_secs(60)))
                    .with_provider(Provider::AlphaVantage));
            }
            let info = redact_key(info, api_key);
            if info.contains("premium endpoint") || info.contains("premium feature") {
                return Err(FinanceError::not_entitled(info).with_provider(Provider::AlphaVantage));
            }
            if is_auth_error(&info.to_ascii_lowercase()) {
                return Err(
                    FinanceError::authentication_failed(info).with_provider(Provider::AlphaVantage)
                );
            }
            return Err(FinanceError::provider_error(Provider::AlphaVantage, info));
        }
        Ok(())
    }

    fn map_transport_error(&self, error: &reqwest::Error) -> FinanceError {
        transport_error(Provider::AlphaVantage, self.timeout, error)
    }

    fn check_status(status: StatusCode) -> Result<()> {
        match status {
            StatusCode::OK => Ok(()),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err(FinanceError::authentication_failed(
                    "Alpha Vantage API key invalid or missing. Call alphavantage::init(key) first.",
                )
                .with_provider(Provider::AlphaVantage))
            }
            StatusCode::TOO_MANY_REQUESTS => {
                Err(FinanceError::rate_limited(Some(Duration::from_secs(60)))
                    .with_provider(Provider::AlphaVantage))
            }
            s => Err(FinanceError::external_api(s.as_u16()).with_provider(Provider::AlphaVantage)),
        }
    }

    /// Execute a GET request to the Alpha Vantage API.
    ///
    /// All AV endpoints use the same base URL with `function=` and `apikey=` query params.
    /// Additional params are passed as `&[(&str, &str)]`.
    pub async fn get(&self, function: &str, params: &[(&str, &str)]) -> Result<Value> {
        async {
            self.limiter.acquire().await;

            let mut query: Vec<(&str, &str)> =
                vec![("function", function), ("apikey", &self.api_key)];
            query.extend_from_slice(params);

            debug!(target: log_target!(), "AlphaVantage request: function={function}");
            let resp = self
                .http
                .get(&self.base_url)
                .query(&query)
                .send()
                .await
                .map_err(|error| self.map_transport_error(&error))?;
            let status = resp.status();
            let bytes = resp
                .bytes()
                .await
                .map_err(|error| self.map_transport_error(&error))?;

            Self::check_status(status)?;

            let payload = serde_json::from_slice::<Value>(&bytes).ok();
            if let Some(payload) = &payload {
                Self::check_error_payload(payload, &self.api_key, symbol_param(params).as_deref())?;
            }

            let json = payload.ok_or_else(|| {
                FinanceError::response_structure("response", "Alpha Vantage returned invalid JSON")
            })?;
            Ok(json)
        }
        .await
        .map_err(|error: FinanceError| error.with_provider(Provider::AlphaVantage))
    }

    /// Execute a GET request that returns CSV data whose header starts with `header`.
    pub async fn get_csv(
        &self,
        function: &str,
        params: &[(&str, &str)],
        header: &str,
    ) -> Result<String> {
        async {
            self.limiter.acquire().await;

            let mut query: Vec<(&str, &str)> =
                vec![("function", function), ("apikey", &self.api_key)];
            query.extend_from_slice(params);

            debug!(target: log_target!(), "AlphaVantage CSV request: function={function}");
            let resp = self
                .http
                .get(&self.base_url)
                .query(&query)
                .send()
                .await
                .map_err(|error| self.map_transport_error(&error))?;
            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|error| self.map_transport_error(&error))?;

            Self::check_status(status)?;
            Self::check_csv(
                &body,
                header,
                &self.api_key,
                symbol_param(params).as_deref(),
            )?;
            Ok(body)
        }
        .await
        .map_err(|error: FinanceError| error.with_provider(Provider::AlphaVantage))
    }

    fn check_csv(body: &str, header: &str, api_key: &str, symbol: Option<&str>) -> Result<()> {
        if body.trim_start().starts_with('{') {
            let payload = serde_json::from_str::<Value>(body).map_err(|_| {
                FinanceError::response_structure("response", "Alpha Vantage returned invalid JSON")
            })?;
            Self::check_error_payload(&payload, api_key, symbol)?;
            return Err(FinanceError::response_structure(
                "response",
                "Alpha Vantage returned JSON where CSV was expected",
            ));
        }
        let mut lines = body.lines();
        if !lines.next().is_some_and(|line| line.starts_with(header)) {
            return Err(FinanceError::response_structure(
                "header",
                "Alpha Vantage CSV header does not match",
            ));
        }
        if lines.next().is_some_and(is_spelled_notice) {
            return Err(FinanceError::rate_limited(Some(Duration::from_secs(60)))
                .with_provider(Provider::AlphaVantage));
        }
        Ok(())
    }
}

/// The symbol a request names: its `symbol`, or the `from_currency` and
/// `to_currency` pair spelled `ABCUSD`.
fn symbol_param(params: &[(&str, &str)]) -> Option<String> {
    let param = |name: &str| {
        params
            .iter()
            .find_map(|&(key, value)| (key == name).then_some(value))
    };
    param("symbol").map(str::to_string).or_else(|| {
        let (from, to) = (param("from_currency")?, param("to_currency")?);
        Some(format!("{from}{to}"))
    })
}

/// Throttled CSV endpoints answer with the header and then the first letters of
/// the JSON notice key, one per column (`I,n,f,o,r,m,a`); the notice text is lost.
fn is_spelled_notice(row: &str) -> bool {
    let letters: Option<String> = row
        .split(',')
        .map(|cell| (cell.chars().count() == 1).then_some(cell))
        .collect();
    letters.is_some_and(|letters| {
        ["Information", "Note", "Error Message"]
            .iter()
            .any(|key| key.starts_with(&letters))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(api_key: &str, base_url: &str) -> AlphaVantageClient {
        AlphaVantageClientBuilder::new(api_key)
            .base_url(base_url)
            .timeout(Duration::from_secs(5))
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap()
    }

    #[test]
    fn unscoped_client_targets_the_live_query_url() {
        let built = AlphaVantageClientBuilder::new("key")
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap();
        assert_eq!(built.base_url, "https://www.alphavantage.co/query");
    }

    #[tokio::test]
    async fn csv_request_recognizes_json_authentication_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("function".into(), "DIVIDENDS".into()),
                mockito::Matcher::UrlEncoded("apikey".into(), "test-key".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Information":"Invalid API key. Please visit the support page."}"#)
            .create_async()
            .await;

        let err = client("test-key", &server.url())
            .get_csv("DIVIDENDS", &[], "symbol")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::AuthenticationFailed { .. }));
    }

    const EARNINGS_HEADER: &str =
        "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay";

    #[tokio::test]
    async fn a_malformed_csv_names_alpha_vantage() {
        let error = csv_result("not,a,calendar").await.unwrap_err();
        assert_eq!(error.provider(), Some(Provider::AlphaVantage));
    }

    async fn csv_result(body: &str) -> Result<String> {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/x-download")
            .with_body(body)
            .create_async()
            .await;
        client("test-key", &server.url())
            .get_csv("EARNINGS_CALENDAR", &[], EARNINGS_HEADER)
            .await
    }

    #[tokio::test]
    async fn a_throttled_csv_body_is_rate_limited() {
        let err = csv_result(
            "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay\r\nI,n,f,o,r,m,a\r\n",
        )
        .await
        .unwrap_err();
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err}");
    }

    #[tokio::test]
    async fn a_json_body_on_a_csv_endpoint_is_mapped_like_json() {
        let err = csv_result(
            r#"{"Information": "Please query the demo URLs at no more than 2 requests per second."}"#,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err}");

        let err = csv_result(r#"{"unexpected": true}"#).await.unwrap_err();
        assert!(
            matches!(err, FinanceError::ResponseStructure { .. }),
            "{err}"
        );
    }

    #[tokio::test]
    async fn an_unexpected_csv_header_is_an_error() {
        let err = csv_result("ticker,company\nIBM,IBM\n").await.unwrap_err();
        assert!(
            matches!(err, FinanceError::ResponseStructure { .. }),
            "{err}"
        );
    }

    #[tokio::test]
    async fn a_csv_body_with_the_expected_header_passes() {
        let body = "symbol,name,reportDate,fiscalDateEnding,estimate,currency,timeOfTheDay\r\n\
                    ABVX,ABIVAX SA,2026-12-14,2026-09-30,-1.27,USD,post-market\r\n";
        assert_eq!(csv_result(body).await.unwrap(), body);
    }

    #[tokio::test]
    async fn rate_limited_status_outranks_the_json_body() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(429)
            .with_header("content-type", "application/json")
            .with_body(r#"{"Error Message":"Invalid API call."}"#)
            .create_async()
            .await;

        let err = client("test-key", &server.url())
            .get("OVERVIEW", &[])
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::RateLimited { .. }));
        assert!(err.is_retriable());
    }

    async fn error_for(body: &str) -> FinanceError {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await;
        client("test-key", &server.url())
            .get("GLOBAL_QUOTE", &[("symbol", "IBM")])
            .await
            .unwrap_err()
    }

    const INVALID_KEY: &str = r#"{"Error Message": "the parameter apikey is invalid or missing. Please claim your free API key on (https://www.alphavantage.co/support/#api-key). It should take less than 20 seconds."}"#;

    #[tokio::test]
    async fn an_invalid_key_error_message_is_an_authentication_failure() {
        let err = error_for(INVALID_KEY).await;
        assert!(
            matches!(err, FinanceError::AuthenticationFailed { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_invalid_api_call_stays_an_invalid_parameter() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body(r#"{"Error Message": "Invalid API call. Please retry or visit the documentation (https://www.alphavantage.co/documentation/) for REAL_GDP."}"#)
            .create_async()
            .await;
        let err = client("test-key", &server.url())
            .get("REAL_GDP", &[])
            .await
            .unwrap_err();
        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_error_message_for_a_symbol_request_is_symbol_not_found() {
        let err = error_for(
            r#"{"Error Message": "Invalid API call. Please retry or visit the documentation (https://www.alphavantage.co/documentation/) for GLOBAL_QUOTE."}"#,
        )
        .await;
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "IBM"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_error_message_for_a_symbol_csv_request_is_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_body(r#"{"Error Message": "Invalid API call."}"#)
            .create_async()
            .await;
        let err = client("test-key", &server.url())
            .get_csv("DIVIDENDS", &[("symbol", "NOPE")], "symbol")
            .await
            .unwrap_err();
        assert!(
            matches!(&err, FinanceError::SymbolNotFound { symbol: Some(s), .. } if s == "NOPE"),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn the_daily_quota_waits_a_day() {
        let err = error_for(
            r#"{"Information": "We have detected your API key as test-key and our standard API rate limit is 25 requests per day. Please subscribe to any of the premium plans at https://www.alphavantage.co/premium/ to instantly remove all daily rate limits."}"#,
        )
        .await;
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err}");
        assert_eq!(err.retry_after(), Some(Duration::from_secs(86_400)));
    }

    #[tokio::test]
    async fn a_burst_notice_is_rate_limited() {
        let err = error_for(
            r#"{"Information": "Please query the demo URLs at no more than 2 requests per second."}"#,
        )
        .await;
        assert!(matches!(err, FinanceError::RateLimited { .. }), "{err}");
    }

    #[tokio::test]
    async fn a_premium_parameter_value_is_not_entitled() {
        let err = error_for(
            r#"{"Information": "Thank you for using Alpha Vantage! The outputsize=full parameter value is a premium feature for the TIME_SERIES_DAILY endpoint. You may subscribe to any of the premium plans at https://www.alphavantage.co/premium/ to instantly unlock all premium features"}"#,
        )
        .await;
        assert!(matches!(err, FinanceError::NotEntitled { .. }), "{err}");
    }

    #[tokio::test]
    async fn a_premium_endpoint_is_not_entitled() {
        let information = error_for(
            r#"{"Information": "Thank you for using Alpha Vantage! This is a premium endpoint. You may subscribe to any of the premium plans at https://www.alphavantage.co/premium/ to instantly unlock all premium endpoints"}"#,
        )
        .await;
        assert!(
            matches!(information, FinanceError::NotEntitled { .. }),
            "{information}"
        );

        let sample = error_for(
            r#"{
                "endpoint": "Realtime Options",
                "message": "This is a premium endpoint. ***THE SAMPLE DATA SCHEMA BELOW IS ARTIFICIAL AND FOR ILLUSTRATION PURPOSES ONLY***.",
                "data": [{"contractID": "XXYYZZ999999C00020000", "symbol": "XXYYZZ", "expiration": "2099-99-99", "strike": "20.00", "type": "call"}]
            }"#,
        )
        .await;
        assert!(
            matches!(sample, FinanceError::NotEntitled { .. }),
            "{sample}"
        );
    }

    #[tokio::test]
    async fn errors_never_render_the_api_key() {
        const KEY: &str = "SUPERSECRETKEY123";

        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"Information":"Invalid API key {KEY}. Please visit the support page."}}"#
            ))
            .create_async()
            .await;

        let echoed = client(KEY, &server.url())
            .get("OVERVIEW", &[])
            .await
            .unwrap_err();
        let unreachable = client(KEY, "http://127.0.0.1:1")
            .get("OVERVIEW", &[])
            .await
            .unwrap_err();

        for err in [echoed, unreachable] {
            assert!(!format!("{err}").contains(KEY), "{err}");
            assert!(!format!("{err:?}").contains(KEY), "{err:?}");
        }
    }
}
