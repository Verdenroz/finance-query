//! CFTC Commitments of Traders HTTP client (Socrata public reporting API).
//!
//! Keyless and unauthenticated. Socrata's anonymous tier throttles by
//! rolling-hour request count rather than per-second, so the client only
//! self-paces enough to avoid looking like a burst.

use std::sync::Arc;
use std::time::Duration;

use finance_query_base::NaiveDate;
use reqwest::{Client, StatusCode};
use tracing::debug;

use super::models::{CftcError, CotRow};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::keyless_http_client;
use finance_query_base::support::rate_limiter::RateLimiter;

/// The disaggregated futures-only combined report (Socrata dataset
/// `72hh-3qpy`). This is what "Commitments of Traders" means for the physical
/// commodities it covers (agriculture, energy, metals). Financial futures
/// (equity indices, rates, currencies) are reported separately by the CFTC
/// in the Traders in Financial Futures report, which this adapter does not
/// serve.
pub(super) const CFTC_BASE: &str = "https://publicreporting.cftc.gov/resource/72hh-3qpy.json";

/// Weekly reports; 104 rows covers roughly two years of history when the
/// caller names no range.
const DEFAULT_ROW_LIMIT: u32 = 104;

/// Row cap for a dated range: weekly reports since 2006 are about 1,100 rows
/// per contract, so this never truncates a real range.
const RANGE_ROW_LIMIT: u32 = 10_000;

pub(super) struct CftcClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl CftcClient {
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

    /// Fetch weekly COT rows for one `cftc_contract_market_code`, newest
    /// first (the order requested via Socrata's `$order`): every report dated
    /// within `range` (inclusive), or the latest 104 without one.
    pub(super) async fn commitments_of_traders(
        &self,
        contract_code: &str,
        range: Option<(NaiveDate, NaiveDate)>,
    ) -> Result<Vec<CotRow>> {
        async {
            self.limiter.acquire().await;

            let code_clause = format!("cftc_contract_market_code='{}'", escape_soql(contract_code));
            let (where_clause, limit) = match range {
                Some((start, end)) => (
                    format!(
                        "{code_clause} AND report_date_as_yyyy_mm_dd between \
                         '{start}T00:00:00' and '{end}T00:00:00'"
                    ),
                    RANGE_ROW_LIMIT,
                ),
                None => (code_clause, DEFAULT_ROW_LIMIT),
            };
            debug!(target: log_target!(), "CFTC request: {where_clause}");

            let resp = self
                .http
                .get(&self.base_url)
                .query(&[
                    ("$where", where_clause.as_str()),
                    ("$order", "report_date_as_yyyy_mm_dd DESC"),
                    ("$limit", &limit.to_string()),
                ])
                .send()
                .await?;
            let status = resp.status();
            let bytes = resp.bytes().await?;

            if !status.is_success() {
                return Err(Self::map_error(status, &bytes, contract_code));
            }

            serde_json::from_slice(&bytes).map_err(|e| {
                FinanceError::response_structure(
                    "cftc.commitments_of_traders",
                    format!("unrecognised CFTC payload: {e}"),
                )
            })
        }
        .await
        .map_err(|error| error.with_provider(Provider::Cftc))
    }

    fn map_error(status: StatusCode, body: &[u8], contract_code: &str) -> FinanceError {
        // Checked before the body: a throttled response carries no useful
        // explanation of the query.
        if status == StatusCode::TOO_MANY_REQUESTS {
            return FinanceError::rate_limited(None).with_provider(Provider::Cftc);
        }
        let message = serde_json::from_slice::<CftcError>(body)
            .ok()
            .and_then(|err| err.message);
        match message {
            Some(message) if status.is_server_error() => {
                FinanceError::server(status.as_u16(), format!("{contract_code}: {message}"))
                    .with_provider(Provider::Cftc)
            }
            Some(message) => {
                FinanceError::provider_error(Provider::Cftc, format!("{contract_code}: {message}"))
            }
            None => FinanceError::external_api(status.as_u16()).with_provider(Provider::Cftc),
        }
    }
}

/// Escape a value for safe inclusion inside a SoQL string literal by
/// doubling embedded single quotes (SoQL's own escaping convention),
/// preventing a crafted symbol from breaking out of the `$where` clause.
fn escape_soql(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_quotes_are_doubled() {
        assert_eq!(escape_soql("088691"), "088691");
        assert_eq!(escape_soql("O'BRIEN"), "O''BRIEN");
        assert_eq!(escape_soql("088691' OR '1'='1"), "088691'' OR ''1''=''1");
    }
}
