//! TreasuryDirect securities HTTP client.
//!
//! Keyless. Every endpoint answers a JSON array of flat rows whose values are
//! all strings, with `""` for a value not yet announced.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use tracing::debug;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{check_status, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const TREASURYDIRECT_ORIGIN: &str = "https://www.treasurydirect.gov";
pub(super) const SECURITIES_PATH: &str = "/TA_WS/securities";

/// One security row, keyed by TreasuryDirect's camelCase column names.
pub(crate) type SecurityRow = HashMap<String, Option<String>>;

pub(crate) struct TreasuryDirectClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl TreasuryDirectClient {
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

    /// Fetch the rows of one securities endpoint, such as `search` or `upcoming`.
    pub(crate) async fn securities(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Vec<SecurityRow>> {
        self.limiter.acquire().await;

        let url = format!("{}/{endpoint}", self.base_url);
        debug!(target: log_target!(), "TreasuryDirect request: {url}");
        let resp = self
            .http
            .get(&url)
            .query(&[("format", "json")])
            .query(params)
            .send()
            .await?;
        check_status(Provider::FiscalData, resp.status())?;
        let bytes = resp.bytes().await?;

        serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "treasurydirect.securities",
                format!("unrecognised TreasuryDirect response: {e}"),
            )
        })
    }
}
