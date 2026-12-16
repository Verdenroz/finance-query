//! CoinGecko API client with rate limiting.
//!
//! Free public API: 30 requests/minute. No API key required.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, RequestBuilder, StatusCode};
use tracing::debug;

use super::models::{CoinQuoteDTO, GlobalResponseDTO, SearchResponseDTO, TrendingResponseDTO};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::crypto::CoinQuote;
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{encode_path_segment, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const COINGECKO_ORIGIN: &str = "https://api.coingecko.com";
const COINGECKO_PATH: &str = "/api/v3";
/// 30 req/min = 0.5 req/sec
pub(super) const COINGECKO_RATE_PER_SEC: f64 = 0.5;

#[derive(Clone)]
pub(crate) struct CoinGeckoClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl CoinGeckoClient {
    pub fn new(origin: &str, limiter: Arc<RateLimiter>) -> Result<Self> {
        let http = keyless_http_client(Duration::from_secs(30))?;

        Ok(Self {
            http,
            limiter,
            base_url: format!("{origin}{COINGECKO_PATH}"),
        })
    }

    /// Fetch top coins by market cap.
    ///
    /// # Arguments
    ///
    /// * `vs_currency` - Quote currency (e.g., `"usd"`, `"eur"`)
    /// * `count` - Number of coins to return (max 250 per request)
    pub async fn coins(&self, vs_currency: &str, count: usize) -> Result<Vec<CoinQuote>> {
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: coins(vs_currency={vs_currency}, count={count})");
        let resp = self
            .markets_request(vs_currency, None, count.min(250))
            .send()
            .await?;
        CoinGeckoClient::check_status(&resp)?;
        let list: Vec<CoinQuoteDTO> = resp.json().await?;
        Ok(list.into_iter().map(CoinQuote::from).collect())
    }

    /// Fetch a single coin by its CoinGecko ID (e.g., `"bitcoin"`, `"ethereum"`).
    pub async fn coin(&self, id: &str, vs_currency: &str) -> Result<CoinQuote> {
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: coin(id={id})");
        let resp = self
            .markets_request(vs_currency, Some(id), 1)
            .send()
            .await?;
        CoinGeckoClient::check_status(&resp)?;
        let mut list: Vec<CoinQuoteDTO> = resp.json().await?;

        list.pop().map(CoinQuote::from).ok_or_else(|| {
            FinanceError::symbol_not_found(id, format!("CoinGecko returned no coin for id '{id}'"))
        })
    }

    /// Fetch OHLC candles for a coin.
    ///
    /// `days` must be one of the public tier's accepted spans
    /// (`1`/`7`/`14`/`30`/`90`/`180`/`365`/`max`); granularity is chosen by
    /// CoinGecko from that span.
    pub async fn ohlc(
        &self,
        id: &str,
        vs_currency: &str,
        days: &str,
    ) -> Result<Vec<super::chart::OhlcRowDTO>> {
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: ohlc(id={id}, vs={vs_currency}, days={days})");
        let resp = self.ohlc_request(id, vs_currency, days).send().await?;
        CoinGeckoClient::check_status(&resp)?;
        Ok(resp.json().await?)
    }

    fn markets_request(
        &self,
        vs_currency: &str,
        ids: Option<&str>,
        per_page: usize,
    ) -> RequestBuilder {
        let request = self
            .http
            .get(format!("{}/coins/markets", self.base_url))
            .query(&[
                ("vs_currency", vs_currency),
                ("order", "market_cap_desc"),
                ("per_page", &per_page.to_string()),
                ("page", "1"),
                ("sparkline", "false"),
            ]);
        match ids {
            Some(ids) => request.query(&[("ids", ids)]),
            None => request,
        }
    }

    fn ohlc_request(&self, id: &str, vs_currency: &str, days: &str) -> RequestBuilder {
        self.http
            .get(format!(
                "{}/coins/{}/ohlc",
                self.base_url,
                encode_path_segment(id)
            ))
            .query(&[("vs_currency", vs_currency), ("days", days)])
    }

    /// Search CoinGecko's coin/exchange/category catalog by free-text query.
    pub async fn search(&self, query: &str) -> Result<SearchResponseDTO> {
        self.limiter.acquire().await;

        let base = &self.base_url;
        let url = format!("{base}/search");
        debug!(target: log_target!(), "CoinGecko request: search(query={query})");
        let resp = self
            .http
            .get(&url)
            .query(&[("query", query)])
            .send()
            .await?;
        CoinGeckoClient::check_status(&resp)?;
        Ok(resp.json().await?)
    }

    /// Fetch coins/nfts/categories trending in the last 24h.
    pub async fn trending(&self) -> Result<TrendingResponseDTO> {
        self.limiter.acquire().await;

        let base = &self.base_url;
        let url = format!("{base}/search/trending");
        debug!(target: log_target!(), "CoinGecko request: trending()");
        let resp = self.http.get(&url).send().await?;
        CoinGeckoClient::check_status(&resp)?;
        Ok(resp.json().await?)
    }

    /// Fetch aggregate global cryptocurrency market statistics.
    pub async fn global(&self) -> Result<GlobalResponseDTO> {
        self.limiter.acquire().await;

        let base = &self.base_url;
        let url = format!("{base}/global");
        debug!(target: log_target!(), "CoinGecko request: global()");
        let resp = self.http.get(&url).send().await?;
        CoinGeckoClient::check_status(&resp)?;
        Ok(resp.json().await?)
    }

    fn check_status(resp: &reqwest::Response) -> Result<()> {
        match resp.status() {
            StatusCode::OK => Ok(()),
            StatusCode::TOO_MANY_REQUESTS => {
                Err(FinanceError::rate_limited(Some(Duration::from_secs(60)))
                    .with_provider(Provider::CoinGecko))
            }
            s => Err(FinanceError::external_api(s.as_u16()).with_provider(Provider::CoinGecko)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> CoinGeckoClient {
        CoinGeckoClient::new("https://x.test", Arc::new(RateLimiter::new(1.0))).unwrap()
    }

    #[test]
    fn markets_request_encodes_caller_values() {
        let request = client()
            .markets_request("usd&per_page=250", Some("bitcoin,ethereum&x=1"), 1)
            .build()
            .unwrap();
        let pairs: Vec<(String, String)> = request.url().query_pairs().into_owned().collect();
        assert!(pairs.contains(&("vs_currency".into(), "usd&per_page=250".into())));
        assert!(pairs.contains(&("ids".into(), "bitcoin,ethereum&x=1".into())));
        assert!(pairs.contains(&("per_page".into(), "1".into())));
        assert_eq!(pairs.len(), 6);
    }

    #[test]
    fn ohlc_request_keeps_the_id_in_one_segment() {
        let request = client()
            .ohlc_request("../../global?x", "usd", "30")
            .build()
            .unwrap();
        assert_eq!(
            request.url().path(),
            "/api/v3/coins/..%2F..%2Fglobal%3Fx/ohlc"
        );
        let pairs: Vec<(String, String)> = request.url().query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            [
                ("vs_currency".to_string(), "usd".to_string()),
                ("days".to_string(), "30".to_string())
            ]
        );
    }
}
