//! CoinGecko API client with rate limiting.
//!
//! Free public API: 30 requests/minute. No API key required.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, RequestBuilder, StatusCode};
use tracing::debug;

use super::models::{
    CoinQuoteDTO, ErrorResponseDTO, GlobalResponseDTO, SearchResponseDTO, TrendingResponseDTO,
};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::crypto::CoinQuote;
use finance_query_base::providers::{Operation, Provider};
use finance_query_base::support::common::{encode_path_segment, keyless_http_client};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const COINGECKO_ORIGIN: &str = "https://api.coingecko.com";
const COINGECKO_PATH: &str = "/api/v3";
/// 30 req/min = 0.5 req/sec
pub(super) const COINGECKO_RATE_PER_SEC: f64 = 0.5;
/// CoinGecko's error code for history older than the keyless tier serves.
const HISTORY_LIMIT_ERROR: u32 = 10012;
/// Largest `per_page` `/coins/markets` honours.
pub(super) const MAX_COINS_PER_PAGE: u32 = 250;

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
    /// * `limit` - Number of coins to return, 1 to [`MAX_COINS_PER_PAGE`]
    pub async fn coins(&self, vs_currency: &str, limit: u32) -> Result<Vec<CoinQuote>> {
        if !(1..=MAX_COINS_PER_PAGE).contains(&limit) {
            return Err(FinanceError::invalid_parameter(
                "limit",
                format!("must be between 1 and {MAX_COINS_PER_PAGE}, got {limit}"),
            ));
        }
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: coins(vs_currency={vs_currency}, limit={limit})");
        let resp = self
            .markets_request(vs_currency, None, limit as usize)
            .send()
            .await?;
        let resp = CoinGeckoClient::check_quote_status(resp, vs_currency).await?;
        let list: Vec<CoinQuoteDTO> = resp.json().await?;
        Ok(list.into_iter().map(CoinQuote::from).collect())
    }

    /// Fetch a single coin by its CoinGecko ID (e.g., `"bitcoin"`, `"ethereum"`).
    ///
    /// A blank or comma-separated `id` is a [`FinanceError::InvalidParameter`],
    /// returned before any request.
    pub async fn coin(&self, id: &str, vs_currency: &str) -> Result<CoinQuote> {
        self.coin_market(id, vs_currency).await.map(CoinQuote::from)
    }

    /// The `/coins/markets` row for one coin, with the fields `CoinQuote` drops.
    pub(crate) async fn coin_market(&self, id: &str, vs_currency: &str) -> Result<CoinQuoteDTO> {
        if id.trim().is_empty() || id.contains(',') {
            return Err(FinanceError::invalid_parameter(
                "id",
                "must be one coin id, not blank or comma-separated",
            ));
        }
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: coin(id={id})");
        let resp = self
            .markets_request(vs_currency, Some(id), 1)
            .send()
            .await?;
        let resp = CoinGeckoClient::check_coin_status(resp, id, vs_currency).await?;
        let mut list: Vec<CoinQuoteDTO> = resp.json().await?;

        list.pop().ok_or_else(|| {
            FinanceError::symbol_not_found(id, format!("CoinGecko returned no coin for id '{id}'"))
        })
    }

    /// Fetch OHLC candles for a coin.
    ///
    /// `days` must be one of the public tier's accepted spans
    /// (`1`/`7`/`14`/`30`/`90`/`180`/`365`/`max`); granularity is chosen by
    /// CoinGecko from that span.
    ///
    /// The keyless tier answers history past 365 days with a 401, which maps
    /// to `NotSupported` so dispatch tries the next provider.
    pub async fn ohlc(
        &self,
        id: &str,
        vs_currency: &str,
        days: &str,
    ) -> Result<Vec<super::chart::OhlcRowDTO>> {
        self.limiter.acquire().await;

        debug!(target: log_target!(), "CoinGecko request: ohlc(id={id}, vs={vs_currency}, days={days})");
        let resp = self.ohlc_request(id, vs_currency, days).send().await?;
        if resp.status() == StatusCode::UNAUTHORIZED {
            let body = resp.bytes().await?;
            return Err(match serde_json::from_slice::<ErrorResponseDTO>(&body) {
                Ok(e) if e.error.status.error_code == HISTORY_LIMIT_ERROR => {
                    Operation::Chart.not_supported(Provider::CoinGecko)
                }
                _ => FinanceError::external_api(StatusCode::UNAUTHORIZED.as_u16())
                    .with_provider(Provider::CoinGecko),
            });
        }
        let resp = CoinGeckoClient::check_coin_status(resp, id, vs_currency).await?;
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

    /// For a request about one coin, a 404 names an unknown coin id.
    async fn check_coin_status(
        resp: reqwest::Response,
        id: &str,
        vs_currency: &str,
    ) -> Result<reqwest::Response> {
        match resp.status() {
            StatusCode::NOT_FOUND => Err(FinanceError::symbol_not_found(
                id,
                format!("CoinGecko lists no coin with id '{id}'"),
            )),
            _ => CoinGeckoClient::check_quote_status(resp, vs_currency).await,
        }
    }

    /// For a request priced in a quote currency, a 400 names an unknown one.
    async fn check_quote_status(
        resp: reqwest::Response,
        vs_currency: &str,
    ) -> Result<reqwest::Response> {
        match resp.status() {
            StatusCode::BAD_REQUEST => {
                let body: serde_json::Value = resp.json().await.unwrap_or_default();
                let reason = body["error"].as_str().unwrap_or("rejected");
                Err(FinanceError::invalid_parameter(
                    "vs_currency",
                    format!("CoinGecko: {reason} ('{vs_currency}')"),
                ))
            }
            _ => CoinGeckoClient::check_status(&resp).map(|()| resp),
        }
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

    fn test_client(origin: &str) -> CoinGeckoClient {
        CoinGeckoClient::new(origin, Arc::new(RateLimiter::new(100.0))).unwrap()
    }

    #[tokio::test]
    async fn coins_rejects_a_limit_outside_the_page_size_without_a_request() {
        let mut server = mockito::Server::new_async().await;
        let never = server
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        for limit in [0, MAX_COINS_PER_PAGE + 1] {
            let err = test_client(&server.url())
                .coins("usd", limit)
                .await
                .unwrap_err();
            assert!(
                matches!(err, FinanceError::InvalidParameter { .. }),
                "{limit}: {err:?}"
            );
        }
        never.assert_async().await;
    }

    #[tokio::test]
    async fn coin_rejects_a_blank_or_comma_id_without_a_request() {
        let mut server = mockito::Server::new_async().await;
        let never = server
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        for id in ["", "  ", "bitcoin,ethereum"] {
            let err = test_client(&server.url())
                .coin(id, "usd")
                .await
                .unwrap_err();
            assert!(
                matches!(&err, FinanceError::InvalidParameter { param, .. } if param == "id"),
                "{id:?}: {err:?}"
            );
        }
        never.assert_async().await;
    }

    #[tokio::test]
    async fn history_past_the_keyless_window_is_not_supported() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/coins/bitcoin/ohlc")
            .match_query(mockito::Matcher::Any)
            .with_status(401)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../tests/fixtures/coingecko/ohlc_past_365_days.json"
            ))
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ohlc("bitcoin", "usd", "max")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::NotSupported { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn coins_sends_the_limit_as_the_page_size() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::UrlEncoded(
                "per_page".into(),
                "250".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../tests/fixtures/coingecko/markets.json"
            ))
            .create_async()
            .await;

        let coins = test_client(&server.url())
            .coins("usd", MAX_COINS_PER_PAGE)
            .await
            .unwrap();
        assert_eq!(coins.len(), 2);
    }

    #[test]
    fn markets_request_encodes_caller_values() {
        let request = test_client("https://x.test")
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
        let request = test_client("https://x.test")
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

    #[tokio::test]
    async fn an_unknown_coin_chart_is_not_found() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/coins/btc/ohlc")
            .match_query(mockito::Matcher::Any)
            .with_status(404)
            .with_body(r#"{"error":"coin not found"}"#)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .ohlc("btc", "usd", "1")
            .await
            .unwrap_err();

        assert!(
            matches!(err, FinanceError::SymbolNotFound { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_unknown_quote_currency_is_an_invalid_parameter() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_body(r#"{"error":"invalid vs_currency"}"#)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .coin_market("bitcoin", "zzz")
            .await
            .unwrap_err();

        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn an_unknown_quote_currency_for_the_coin_list_is_an_invalid_parameter() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/api/v3/coins/markets")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .with_body(r#"{"error":"invalid vs_currency"}"#)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .coins("zzz", 10)
            .await
            .unwrap_err();

        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }
}
