//! Kraken public market-data HTTP client.
//!
//! `api.kraken.com/0/public/*` needs no key and is reachable from the US,
//! which is the reason this provider exists alongside Binance.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::debug;

use super::models::{
    KrakenCandle, KrakenEnvelope, KrakenTicker, OhlcEntry, OhlcResult, TickerResult,
};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{check_status, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const KRAKEN_BASE: &str = "https://api.kraken.com/0/public";

pub(super) struct KrakenClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl KrakenClient {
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

    /// Fetch the ticker for one pair.
    ///
    /// Kraken keys the result by *its own* pair name, which often differs from
    /// the one requested (`XBTUSD` comes back as `XXBTZUSD`), so the single
    /// entry is taken positionally rather than looked up.
    pub(super) async fn ticker(&self, pair: &str) -> Result<KrakenTicker> {
        let result: TickerResult = self.get("Ticker", &[("pair", pair)], pair).await?;
        result.into_values().next().ok_or_else(|| {
            FinanceError::symbol_not_found(pair, "Kraken returned no ticker for this pair")
        })
    }

    /// Fetch OHLC candles for one pair at `interval_minutes`, starting after
    /// `since` (unix seconds).
    pub(super) async fn ohlc(
        &self,
        pair: &str,
        interval_minutes: u32,
        since: i64,
    ) -> Result<Vec<KrakenCandle>> {
        let interval = interval_minutes.to_string();
        let since = since.max(0).to_string();
        let result: OhlcResult = self
            .get(
                "OHLC",
                &[("pair", pair), ("interval", &interval), ("since", &since)],
                pair,
            )
            .await?;

        // The map holds one market plus a `"last"` cursor; take the candles.
        result
            .into_values()
            .find_map(|entry| match entry {
                OhlcEntry::Candles(candles) => Some(candles),
                OhlcEntry::Cursor(_) => None,
            })
            .ok_or_else(|| {
                FinanceError::symbol_not_found(pair, "Kraken returned no candles for this pair")
            })
    }

    /// Issue a public GET and unwrap Kraken's `{error, result}` envelope.
    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
        pair: &str,
    ) -> Result<T> {
        self.limiter.acquire().await;
        let url = format!("{}/{endpoint}", self.base_url);
        debug!(target: log_target!(), "Kraken request: {endpoint} {pair}");

        let resp = self.http.get(&url).query(params).send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;

        check_status(Provider::Kraken, status)?;

        let envelope: KrakenEnvelope<T> = serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                format!("kraken.{endpoint}"),
                format!("unrecognised Kraken envelope: {e}"),
            )
        })?;

        // Kraken answers a rejected request with HTTP 200 and a populated
        // `error` array, so the status code alone never means success.
        if !envelope.error.is_empty() {
            let detail = envelope.error.join("; ");
            return Err(if detail.contains("Unknown asset pair") {
                FinanceError::symbol_not_found(pair, detail)
            } else if ["Rate limit", "EService:Throttled", "Too many requests"]
                .iter()
                .any(|marker| detail.contains(marker))
            {
                FinanceError::rate_limited(None).with_provider(Provider::Kraken)
            } else if detail.contains("EService:Unavailable") || detail.contains("EService:Busy") {
                FinanceError::server(StatusCode::SERVICE_UNAVAILABLE.as_u16(), detail)
                    .with_provider(Provider::Kraken)
            } else {
                FinanceError::provider_error(Provider::Kraken, detail)
            });
        }

        envelope.result.ok_or_else(|| {
            FinanceError::response_structure(
                format!("kraken.{endpoint}.result"),
                "Kraken reported no error but returned no result",
            )
        })
    }
}
