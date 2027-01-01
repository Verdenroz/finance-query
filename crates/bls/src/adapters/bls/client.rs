//! BLS Public Data API HTTP client.
//!
//! Dual-mode: with no `BLS_API_KEY` the keyless v1 route is used (25
//! queries/day per IP, ~3 years of history); with a key the v2 route is used
//! (500 queries/day, 20 years, plus series catalog metadata).

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Datelike, Utc};
use reqwest::Client;
use tracing::debug;

use super::models::{BlsResponse, BlsSeries};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::calendar::new_york_date;
use finance_query_base::support::common::{check_status, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

/// BLS states no reset time for its daily request threshold.
const DAILY_THRESHOLD_RESET: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) const BLS_BASE: &str = "https://api.bls.gov/publicAPI";

/// Years of history requested on the keyed v2 route. Its documented maximum
/// per request.
const V2_YEARS: i32 = 20;

/// Which API tier a client talks to, decided by whether a key is configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Tier {
    /// Keyless v1: ~3 years of history, 25 queries/day per IP.
    V1,
    /// Keyed v2: 20 years of history, 500 queries/day, catalog metadata.
    V2(String),
}

impl Tier {
    /// Pick the tier from the key set on the `Providers` builder, falling
    /// back to `BLS_API_KEY`: a key upgrades to v2.
    pub(super) fn from_scope_or_env() -> Self {
        finance_query_base::support::keys::scoped_key("bls")
            .map(|scoped| scoped.api_key)
            .filter(|key| !key.trim().is_empty())
            .or_else(|| std::env::var("BLS_API_KEY").ok())
            .filter(|key| !key.trim().is_empty())
            .map_or(Self::V1, Self::V2)
    }

    pub(super) fn version(&self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2(_) => "v2",
        }
    }
}

pub(super) struct BlsClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
    tier: Tier,
}

impl BlsClient {
    pub(super) fn new(
        timeout: Duration,
        limiter: Arc<RateLimiter>,
        base_url: impl Into<String>,
        tier: Tier,
    ) -> Result<Self> {
        Ok(Self {
            http: keyless_http_client(timeout)?,
            limiter,
            base_url: base_url.into(),
            tier,
        })
    }

    /// Remove the registration key from a message BLS wrote, which quotes the
    /// submitted key back when it rejects one.
    fn scrub(&self, message: &str) -> String {
        match &self.tier {
            Tier::V1 => message.to_string(),
            Tier::V2(key) => finance_query_base::support::common::keyed::redact_key(message, key),
        }
    }

    /// Fetch one series by its native BLS id (e.g. `"CUUR0000SA0"`).
    ///
    /// Observations come back newest-first, as BLS orders them.
    pub(super) async fn series(&self, series_id: &str) -> Result<BlsSeries> {
        self.series_at(series_id, Utc::now()).await
    }

    pub(super) async fn series_at(&self, series_id: &str, now: DateTime<Utc>) -> Result<BlsSeries> {
        self.limiter.acquire().await;

        let url = match &self.tier {
            // v1 has no request body; the series id is the last path segment.
            Tier::V1 => format!(
                "{}/v1/timeseries/data/{}",
                self.base_url,
                finance_query_base::support::common::encode_path_segment(series_id)
            ),
            Tier::V2(_) => format!("{}/v2/timeseries/data/", self.base_url),
        };
        debug!(target: log_target!(), "BLS request ({}): {series_id}", self.tier.version());

        let request = match &self.tier {
            Tier::V1 => self.http.get(&url),
            Tier::V2(key) => {
                let end = new_york_date(now).year();
                let start = end - V2_YEARS + 1;
                self.http.post(&url).json(&serde_json::json!({
                    "seriesid": [series_id],
                    "registrationkey": key,
                    "startyear": start.to_string(),
                    "endyear": end.to_string(),
                    "catalog": true,
                }))
            }
        };

        let resp = request.send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;

        check_status(Provider::Bls, status)?;

        let parsed: BlsResponse = serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "bls.response",
                format!("unrecognised BLS envelope: {e}"),
            )
        })?;

        if parsed.status != "REQUEST_SUCCEEDED" {
            let context = self.scrub(&format!("{}: {}", parsed.status, parsed.message.join("; ")));
            let normalized = context.to_ascii_lowercase();
            // The threshold message can name the registration key, so this goes first.
            if normalized.contains("threshold") {
                return Err(FinanceError::rate_limited(Some(DAILY_THRESHOLD_RESET))
                    .with_provider(Provider::Bls));
            }
            if [
                "registration key",
                "registrationkey",
                "provided by the user is invalid",
            ]
            .iter()
            .any(|rejection| normalized.contains(rejection))
            {
                return Err(
                    FinanceError::authentication_failed(context).with_provider(Provider::Bls)
                );
            }
            return Err(FinanceError::provider_error(Provider::Bls, context));
        }

        let series = parsed
            .results
            .and_then(|r| r.series.into_iter().next())
            .ok_or_else(|| {
                FinanceError::response_structure(
                    "bls.Results.series",
                    "BLS returned no series block",
                )
            })?;

        // An unknown series id still reports REQUEST_SUCCEEDED, with the
        // complaint in `message` and an empty data array.
        if series.data.is_empty() {
            return Err(FinanceError::symbol_not_found(
                series_id,
                if parsed.message.is_empty() {
                    "BLS returned no observations for this series".to_string()
                } else {
                    self.scrub(&parsed.message.join("; "))
                },
            ));
        }
        Ok(series)
    }
}
