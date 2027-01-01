//! Binance public market-data HTTP client.
//!
//! Talks to `data-api.binance.vision`, the market-data-only host: it serves
//! the same public endpoints as `api.binance.com` but carries no account or
//! trading routes, so no key exists to leak.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::debug;

use super::models::{BinanceError, Kline, Ticker24hr};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::keyed::rate_limited;
use finance_query_base::support::common::{keyless_http_client, status_error};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const BINANCE_BASE: &str = "https://data-api.binance.vision";

/// Binance's per-request candle cap.
pub(super) const MAX_KLINES: u32 = 1000;

/// Error codes Binance sends with a 400 for an unlisted market and for a
/// symbol with characters no market can carry.
const UNKNOWN_SYMBOL_CODES: [i64; 2] = [-1121, -1100];

pub(super) struct BinanceClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl BinanceClient {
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

    /// Fetch rolling 24-hour statistics for one market.
    pub(super) async fn ticker_24hr(&self, symbol: &str) -> Result<Ticker24hr> {
        self.limiter.acquire().await;
        let url = format!("{}/api/v3/ticker/24hr", self.base_url);
        debug!(target: log_target!(), "Binance request: ticker/24hr {symbol}");

        let resp = self
            .http
            .get(&url)
            .query(&[("symbol", symbol)])
            .send()
            .await?;
        let bytes = Self::body(resp, symbol).await?;

        serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "binance.ticker24hr",
                format!("unrecognised Binance ticker payload: {e}"),
            )
        })
    }

    /// Fetch up to [`MAX_KLINES`] candles for one market starting at
    /// `start_ms`, ending no later than `end_ms`.
    pub(super) async fn klines(
        &self,
        symbol: &str,
        interval: &str,
        start_ms: i64,
        end_ms: i64,
        limit: u32,
    ) -> Result<Vec<Kline>> {
        self.limiter.acquire().await;
        let url = format!("{}/api/v3/klines", self.base_url);
        debug!(target: log_target!(), "Binance request: klines {symbol} {interval} from {start_ms}");

        let start = start_ms.max(0).to_string();
        let end = end_ms.to_string();
        let limit = limit.clamp(1, MAX_KLINES).to_string();
        let resp = self
            .http
            .get(&url)
            .query(&[
                ("symbol", symbol),
                ("interval", interval),
                ("startTime", &start),
                ("endTime", &end),
                ("limit", &limit),
            ])
            .send()
            .await?;
        let bytes = Self::body(resp, symbol).await?;

        serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "binance.klines",
                format!("unrecognised Binance kline payload: {e}"),
            )
        })
    }

    /// Read a response body, turning a non-2xx into the right error.
    async fn body(resp: reqwest::Response, symbol: &str) -> Result<Vec<u8>> {
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.bytes().await?;
        if status.is_success() {
            return Ok(bytes.to_vec());
        }

        let detail = serde_json::from_slice::<BinanceError>(&bytes).ok();
        let code = detail.as_ref().and_then(|e| e.code);
        let msg = detail.and_then(|e| e.msg);
        Err(match status {
            StatusCode::BAD_REQUEST if code.is_some_and(|c| UNKNOWN_SYMBOL_CODES.contains(&c)) => {
                FinanceError::symbol_not_found(
                    symbol,
                    msg.unwrap_or_else(|| "Binance rejected this market symbol".to_string()),
                )
            }
            StatusCode::BAD_REQUEST => FinanceError::provider_error(
                Provider::Binance,
                msg.unwrap_or_else(|| "Binance rejected the request".to_string()),
            ),
            // 418 is Binance's "you ignored a 429 and are now banned".
            StatusCode::IM_A_TEAPOT | StatusCode::TOO_MANY_REQUESTS => {
                rate_limited(&headers).with_provider(Provider::Binance)
            }
            // 451 is the geo-block: Binance restricts some regions (US retail).
            StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS => FinanceError::provider_error(
                Provider::Binance,
                "not available from this region; route CRYPTO to Kraken or CoinGecko",
            ),
            s => status_error(Provider::Binance, s),
        })
    }
}
