//! World Bank Open Data HTTP client.
//!
//! Keyless and unauthenticated. The World Bank publishes no hard rate limit,
//! so the client paces itself conservatively rather than relying on the
//! service to push back.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::debug;

use super::models::{WorldBankObservation, WorldBankResponse};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{check_status, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const WORLDBANK_BASE: &str = "https://api.worldbank.org/v2";

/// One page big enough for any single-country indicator series (the longest
/// run to date is ~65 annual observations), so pagination never kicks in.
const PER_PAGE: u32 = 20_000;
/// Message id for a country or indicator code the API does not know.
const INVALID_VALUE_ID: &str = "120";
/// Message id World Bank sends with a 200 while the service is down.
const UNAVAILABLE_ID: &str = "105";

pub(super) struct WorldBankClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl WorldBankClient {
    pub(super) fn new(
        timeout: Duration,
        limiter: Arc<RateLimiter>,
        base_url: impl Into<String>,
    ) -> Result<Self> {
        Ok(Self {
            http: keyless_http_client(timeout)?,
            limiter,
            base_url: base_url.into(),
        })
    }

    /// Fetch every observation of `indicator` for `country`, newest first (the
    /// order the API returns).
    ///
    /// `country` is an ISO-2/ISO-3 code, an aggregate code such as `WLD` or
    /// `EMU`, or `all`.
    pub(super) async fn indicator(
        &self,
        country: &str,
        indicator: &str,
    ) -> Result<Vec<WorldBankObservation>> {
        self.limiter.acquire().await;

        let url = format!(
            "{}/country/{}/indicator/{}",
            self.base_url,
            finance_query_base::support::common::encode_path_segment(country),
            finance_query_base::support::common::encode_path_segment(indicator),
        );
        debug!(target: log_target!(), "World Bank request: {url}");

        let resp = self
            .http
            .get(&url)
            .query(&[
                ("format", "json"),
                ("per_page", &PER_PAGE.to_string()),
                ("page", "1"),
            ])
            .send()
            .await?;
        check_status(Provider::WorldBank, resp.status())?;

        let bytes = resp.bytes().await?;
        let parsed: WorldBankResponse = serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "worldbank.response",
                format!("unrecognised World Bank envelope: {e}"),
            )
        })?;

        if let Some(messages) = parsed.0.message {
            if messages
                .iter()
                .any(|m| m.id.as_deref() == Some(INVALID_VALUE_ID))
            {
                return Err(FinanceError::symbol_not_found(
                    format!("{country}/{indicator}"),
                    "World Bank does not recognise this country or indicator",
                ));
            }
            let detail = messages
                .iter()
                .map(|m| m.describe())
                .collect::<Vec<_>>()
                .join("; ");
            let context = format!("{country}/{indicator}: {detail}");
            if messages
                .iter()
                .any(|m| m.id.as_deref() == Some(UNAVAILABLE_ID))
            {
                return Err(FinanceError::server(
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    context,
                )
                .with_provider(Provider::WorldBank));
            }
            return Err(FinanceError::provider_error(Provider::WorldBank, context));
        }

        let observations = parsed.1.unwrap_or_default();
        if observations.is_empty() {
            return Err(FinanceError::symbol_not_found(
                format!("{country}/{indicator}"),
                "World Bank returned no observations for this country/indicator pair",
            ));
        }
        Ok(observations)
    }
}
