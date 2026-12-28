//! FRED API client with rate limiting and request pooling.

use finance_query_base::init;
use finance_query_base::providers::Provider;
use finance_query_base::support::common::dates::parse_date;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::debug;

use super::models::{MacroObservation, MacroSeries, ReleaseDate};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::support::common::keyed::{
    http_client, is_auth_error, redact_key, transport_error,
};
use finance_query_base::support::rate_limiter::RateLimiter;

const FRED_BASE: &str = "https://api.stlouisfed.org/fred";
pub(super) const FRED_PATH: &str = "/fred";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Text of the 400 FRED sends for a `series_id` it does not know.
const UNKNOWN_SERIES: &str = "The series does not exist";

pub(crate) struct FredClientBuilder {
    api_key: String,
    timeout: Duration,
    base_url: Option<String>,
}

impl FredClientBuilder {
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

    /// Override the API base URL.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    pub(super) fn build_with_limiter(self, limiter: Arc<RateLimiter>) -> Result<FredClient> {
        let scoped = finance_query_base::support::keys::scoped_key("fred");
        let http = http_client(scoped.as_ref(), "fred", self.timeout)?;

        Ok(FredClient {
            api_key: self.api_key,
            http,
            limiter,
            timeout: self.timeout,
            base_url: self.base_url.unwrap_or_else(|| FRED_BASE.to_string()),
        })
    }
}

/// FRED API client. Constructed per-call via [`super::FRED_SINGLETON`].
pub(crate) struct FredClient {
    api_key: String,
    http: Client,
    limiter: Arc<RateLimiter>,
    timeout: Duration,
    base_url: String,
}

impl FredClient {
    fn map_transport_error(&self, error: &reqwest::Error) -> FinanceError {
        transport_error(Provider::Fred, self.timeout, error)
    }

    fn response_error(
        status: StatusCode,
        body: &[u8],
        api_key: &str,
        series_id: Option<&str>,
    ) -> FinanceError {
        let message = serde_json::from_slice::<FredErrorEnvelope>(body)
            .ok()
            .and_then(|error| error.error_message)
            .map(|message| redact_key(&message, api_key))
            .unwrap_or_else(|| format!("FRED returned HTTP {status}"));
        if is_auth_error(&message.to_ascii_lowercase()) {
            return FinanceError::authentication_failed(message).with_provider(Provider::Fred);
        }
        match status {
            StatusCode::BAD_REQUEST => match series_id {
                Some(id) if message.contains(UNKNOWN_SERIES) => {
                    FinanceError::symbol_not_found(id, message)
                }
                _ => FinanceError::invalid_parameter("request", message),
            },
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                FinanceError::authentication_failed(message).with_provider(Provider::Fred)
            }
            StatusCode::TOO_MANY_REQUESTS | StatusCode::LOCKED => {
                FinanceError::rate_limited(Some(Duration::from_secs(60)))
                    .with_provider(Provider::Fred)
            }
            s if s.is_server_error() => {
                FinanceError::server(s.as_u16(), message).with_provider(Provider::Fred)
            }
            s => FinanceError::external_api(s.as_u16()).with_provider(Provider::Fred),
        }
    }

    async fn decode_json<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
        field: &str,
        series_id: Option<&str>,
    ) -> Result<T> {
        async {
            let status = response.status();
            let bytes = response
                .bytes()
                .await
                .map_err(|error| self.map_transport_error(&error))?;
            if !status.is_success() {
                return Err(Self::response_error(
                    status,
                    &bytes,
                    &self.api_key,
                    series_id,
                ));
            }
            serde_json::from_slice(&bytes).map_err(|error| {
                FinanceError::response_structure(
                    field.to_string(),
                    format!("Failed to deserialize FRED response: {error}"),
                )
            })
        }
        .await
        .map_err(|error| error.with_provider(Provider::Fred))
    }

    /// Rate-limited GET against a FRED path, deserialized into `T`.
    ///
    /// The api key and `file_type=json` are always appended, so callers pass
    /// only the endpoint-specific parameters.
    pub async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        self.limiter.acquire().await;

        let url = format!("{}/{path}", self.base_url);
        let mut query: Vec<(&str, &str)> = vec![("api_key", &self.api_key), ("file_type", "json")];
        query.extend_from_slice(params);

        debug!(target: log_target!(), "FRED request: {path}");
        let response = self
            .http
            .get(&url)
            .query(&query)
            .send()
            .await
            .map_err(|error| self.map_transport_error(&error))?;
        let series_id = params
            .iter()
            .find(|(name, _)| *name == "series_id")
            .map(|(_, id)| *id);
        self.decode_json(response, path, series_id).await
    }

    /// Fetch all observations for a FRED series by ID (e.g., `"FEDFUNDS"`, `"CPIAUCSL"`).
    pub async fn series(&self, series_id: &str) -> Result<MacroSeries> {
        self.observations(series_id, &[]).await
    }

    /// Fetch only the most recent observation for a series.
    ///
    /// Pollers reading one value would otherwise download the whole history.
    pub async fn latest_observation(&self, series_id: &str) -> Result<Option<MacroObservation>> {
        let series = self
            .observations(series_id, &[("sort_order", "desc"), ("limit", "1")])
            .await?;
        Ok(series.observations.into_iter().next())
    }

    /// Query `series/observations` with optional endpoint parameters.
    async fn observations(&self, series_id: &str, extra: &[(&str, &str)]) -> Result<MacroSeries> {
        let mut params = vec![("series_id", series_id)];
        params.extend_from_slice(extra);
        let json: serde_json::Value = self.get_json("series/observations", &params).await?;

        let observations = json
            .get("observations")
            .and_then(|v| v.as_array())
            .ok_or_else(|| {
                FinanceError::response_structure(
                    "observations",
                    "FRED response missing observations array",
                )
            })?
            .iter()
            .filter_map(|obs| {
                let date = obs.get("date")?.as_str()?;
                let raw = obs.get("value")?.as_str()?;
                let value = if raw == "." {
                    None
                } else {
                    raw.parse::<f64>().ok()
                };
                Some(parse_date(date).map(|date| init!(MacroObservation { date, value })))
            })
            .map(|obs| {
                obs.ok_or_else(|| {
                    FinanceError::response_structure("observations.date", "malformed date")
                })
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(init!(MacroSeries {
            id: series_id.to_string(),
            observations,
        }))
    }

    /// Fetch scheduled economic-data release dates over `[from, to]`.
    ///
    /// FRED returns at most 1000 dates per request, so this follows `offset`
    /// until the response's `count` is reached. More than
    /// 20 pages is reported as an error rather than cut short.
    pub async fn release_dates(&self, from: &str, to: &str) -> Result<Vec<ReleaseDate>> {
        let mut dates = Vec::new();
        for page in 0..MAX_RELEASE_DATE_PAGES {
            let offset = (page * RELEASE_DATES_PAGE_SIZE).to_string();
            let limit = RELEASE_DATES_PAGE_SIZE.to_string();
            let json: serde_json::Value = self
                .get_json(
                    "releases/dates",
                    &[
                        ("include_release_dates_with_no_data", "true"),
                        ("sort_order", "asc"),
                        ("realtime_start", from),
                        ("realtime_end", to),
                        ("limit", &limit),
                        ("offset", &offset),
                    ],
                )
                .await?;

            let rows = json
                .get("release_dates")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    FinanceError::response_structure(
                        "release_dates",
                        "FRED response missing release_dates array",
                    )
                })?;
            dates.extend(rows.iter().filter_map(|rd| {
                Some(init!(ReleaseDate {
                    release_id: rd.get("release_id")?.as_i64()?,
                    release_name: rd.get("release_name")?.as_str()?.to_string(),
                    date: parse_date(rd.get("date")?.as_str()?)?,
                }))
            }));

            let fetched = page * RELEASE_DATES_PAGE_SIZE + rows.len();
            let total = json
                .get("count")
                .and_then(serde_json::Value::as_u64)
                .map_or(fetched, |count| count as usize);
            if rows.len() < RELEASE_DATES_PAGE_SIZE || fetched >= total {
                return Ok(dates);
            }
        }
        Err(FinanceError::response_structure(
            "release_dates",
            format!(
                "FRED release dates span more than {} pages of {}",
                MAX_RELEASE_DATE_PAGES, RELEASE_DATES_PAGE_SIZE
            ),
        ))
    }
}

/// FRED's maximum `limit` for `releases/dates`.
const RELEASE_DATES_PAGE_SIZE: usize = 1000;
/// Pages followed before giving up.
const MAX_RELEASE_DATE_PAGES: usize = 20;

#[derive(serde::Deserialize)]
struct FredErrorEnvelope {
    error_message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(api_key: &str, base_url: &str) -> FredClient {
        FredClientBuilder::new(api_key)
            .timeout(Duration::from_secs(5))
            .base_url(base_url)
            .build_with_limiter(Arc::new(RateLimiter::new(100.0)))
            .unwrap()
    }

    #[tokio::test]
    async fn a_malformed_response_names_fred() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", mockito::Matcher::Any)
            .match_query(mockito::Matcher::Any)
            .with_body("not json")
            .create_async()
            .await;
        let error = client("test-key", &server.url())
            .get_json::<serde_json::Value>("series/observations", &[])
            .await
            .unwrap_err();
        assert_eq!(error.provider(), Some(Provider::Fred));
    }

    #[tokio::test]
    async fn errors_never_render_the_api_key() {
        const KEY: &str = "SUPERSECRETKEY123";

        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"error_code":400,"error_message":"api_key {KEY} is not registered"}}"#
            ))
            .create_async()
            .await;

        let echoed = client(KEY, &server.url()).series("GDP").await.unwrap_err();
        let unreachable = client(KEY, "http://127.0.0.1:1")
            .series("GDP")
            .await
            .unwrap_err();

        for err in [echoed, unreachable] {
            assert!(!format!("{err}").contains(KEY), "{err}");
            assert!(!format!("{err:?}").contains(KEY), "{err:?}");
        }
    }

    async fn bad_request(server: &mut mockito::Server, message: &str) -> mockito::Mock {
        server
            .mock("GET", "/series/observations")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({"error_code": 400, "error_message": message}).to_string())
            .create_async()
            .await
    }

    #[tokio::test]
    async fn an_unknown_series_is_symbol_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _mock = bad_request(&mut server, "Bad Request.  The series does not exist.").await;

        let error = client("test-key", &server.url())
            .series("NOSUCHSERIES")
            .await
            .unwrap_err();
        match error {
            FinanceError::SymbolNotFound {
                symbol, provider, ..
            } => {
                assert_eq!(symbol.as_deref(), Some("NOSUCHSERIES"));
                assert_eq!(provider, Some(Provider::Fred));
            }
            other => panic!("expected SymbolNotFound, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn other_bad_requests_stay_invalid_parameter() {
        let mut server = mockito::Server::new_async().await;
        let _mock = bad_request(
            &mut server,
            "Bad Request.  Variable sort_order can only be 'asc' or 'desc'.",
        )
        .await;

        let error = client("test-key", &server.url())
            .series("GDP")
            .await
            .unwrap_err();
        assert!(
            matches!(error, FinanceError::InvalidParameter { .. }),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn release_dates_follow_every_page() {
        let row = |id: usize| serde_json::json!({"release_id": id, "release_name": "R", "date": "2027-01-04"});
        let first: Vec<_> = (0..RELEASE_DATES_PAGE_SIZE).map(row).collect();
        let mut server = mockito::Server::new_async().await;
        let _second = server
            .mock("GET", "/releases/dates")
            .match_query(mockito::Matcher::UrlEncoded("offset".into(), "1000".into()))
            .with_body(serde_json::json!({"count": 1001, "release_dates": [row(7)]}).to_string())
            .create_async()
            .await;
        let _first = server
            .mock("GET", "/releases/dates")
            .match_query(mockito::Matcher::UrlEncoded("offset".into(), "0".into()))
            .with_body(serde_json::json!({"count": 1001, "release_dates": first}).to_string())
            .create_async()
            .await;

        let dates = client("test-key", &server.url())
            .release_dates("2027-01-01", "9999-12-31")
            .await
            .unwrap();
        assert_eq!(dates.len(), 1001);
        assert_eq!(dates.last().unwrap().release_id, 7);
    }
}
