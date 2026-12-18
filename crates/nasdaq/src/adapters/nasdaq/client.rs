//! Nasdaq calendar HTTP client.
//!
//! Bot-detection on `api.nasdaq.com` drops any request whose `User-Agent`
//! doesn't look like a browser: even a self-identifying agent like
//! `finance-query/x.y.z` gets the connection reset, confirmed against the
//! live API. This client sends a plain browser-shaped agent instead of
//! `adapters::common::keyless_http_client`'s default.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;

use super::models::{
    NasdaqDividendRow, NasdaqDividendsEnvelope, NasdaqEarningsEnvelope, NasdaqEarningsRow,
    NasdaqIpoEnvelope, NasdaqIpoRow, NasdaqSplitRow, NasdaqSplitsEnvelope, NasdaqStatus,
    NasdaqStatusEnvelope,
};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::check_status;
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const NASDAQ_ORIGIN: &str = "https://api.nasdaq.com";
pub(super) const NASDAQ_PATH: &str = "/api";

const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/120.0 Safari/537.36";

pub(super) struct NasdaqClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl NasdaqClient {
    pub(super) fn new(
        timeout: Duration,
        limiter: Arc<RateLimiter>,
        base_url: impl Into<String>,
    ) -> Result<Self> {
        let http = Client::builder()
            .timeout(timeout)
            .user_agent(BROWSER_USER_AGENT)
            .build()?;
        Ok(Self {
            http,
            limiter,
            base_url: base_url.into(),
        })
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T> {
        self.limiter.acquire().await;
        let url = format!("{}/{path}", self.base_url);
        let resp = self.http.get(&url).query(query).send().await?;
        check_status(Provider::Nasdaq, resp.status())?;
        let bytes = resp.bytes().await?;
        if let Ok(NasdaqStatusEnvelope {
            status: Some(status),
        }) = serde_json::from_slice(&bytes)
        {
            check_r_code(path, status)?;
        }
        serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "nasdaq.response",
                format!("unrecognised Nasdaq envelope: {e}"),
            )
        })
    }

    /// Earnings scheduled to report on `date` (`YYYY-MM-DD`).
    pub(super) async fn earnings_for_date(&self, date: &str) -> Result<Vec<NasdaqEarningsRow>> {
        let envelope: NasdaqEarningsEnvelope = self
            .get_json("calendar/earnings", &[("date", date)])
            .await?;
        Ok(envelope.data.and_then(|d| d.rows).unwrap_or_default())
    }

    /// Dividends going ex-date on `date` (`YYYY-MM-DD`).
    pub(super) async fn dividends_for_date(&self, date: &str) -> Result<Vec<NasdaqDividendRow>> {
        let envelope: NasdaqDividendsEnvelope = self
            .get_json("calendar/dividends", &[("date", date)])
            .await?;
        Ok(envelope
            .data
            .and_then(|d| d.calendar)
            .and_then(|c| c.rows)
            .unwrap_or_default())
    }

    /// Splits taking effect on `date` (`YYYY-MM-DD`).
    pub(super) async fn splits_for_date(&self, date: &str) -> Result<Vec<NasdaqSplitRow>> {
        let envelope: NasdaqSplitsEnvelope =
            self.get_json("calendar/splits", &[("date", date)]).await?;
        Ok(envelope.data.and_then(|d| d.rows).unwrap_or_default())
    }

    /// Priced, upcoming, filed, and withdrawn IPOs for `month` (`YYYY-MM`),
    /// each tagged with the deal-status label they were fetched under.
    pub(super) async fn ipos_for_month(
        &self,
        month: &str,
    ) -> Result<Vec<(&'static str, NasdaqIpoRow)>> {
        let envelope: NasdaqIpoEnvelope = self.get_json("ipo/calendar", &[("date", month)]).await?;
        let Some(data) = envelope.data else {
            return Ok(Vec::new());
        };

        let mut out = Vec::new();
        out.extend(
            data.priced
                .and_then(|r| r.rows)
                .unwrap_or_default()
                .into_iter()
                .map(|r| ("priced", r)),
        );
        out.extend(
            data.upcoming
                .map(|u| u.upcoming_table)
                .and_then(|r| r.rows)
                .unwrap_or_default()
                .into_iter()
                .map(|r| ("expected", r)),
        );
        out.extend(
            data.filed
                .and_then(|r| r.rows)
                .unwrap_or_default()
                .into_iter()
                .map(|r| ("filed", r)),
        );
        out.extend(
            data.withdrawn
                .and_then(|r| r.rows)
                .unwrap_or_default()
                .into_iter()
                .map(|r| ("withdrawn", r)),
        );
        Ok(out)
    }
}

/// Nasdaq answers a rejected request with HTTP 200 and the real status in
/// the body's `rCode`.
fn check_r_code(path: &str, status: NasdaqStatus) -> Result<()> {
    match status.r_code {
        None | Some(200) => Ok(()),
        Some(code) => {
            let message = status
                .b_code_message
                .into_iter()
                .flatten()
                .filter_map(|m| m.error_message)
                .chain(status.developer_message)
                .collect::<Vec<_>>()
                .join("; ");
            Err(FinanceError::provider_error(
                Provider::Nasdaq,
                format!("{path} rCode {code}: {message}"),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::rate_limiter::RateLimiter;

    fn test_client(base_url: &str) -> NasdaqClient {
        NasdaqClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn earnings_for_date_parses_rows() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/calendar/earnings")
            .match_query(mockito::Matcher::UrlEncoded(
                "date".into(),
                "2026-08-25".into(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": {
                        "rows": [{
                            "symbol": "BMO",
                            "time": "time-pre-market",
                            "fiscalQuarterEnding": "Jul/2026",
                            "epsForecast": "$2.72"
                        }]
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let rows = test_client(&server.url())
            .earnings_for_date("2026-08-25")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].symbol.as_deref(), Some("BMO"));
        assert_eq!(rows[0].eps_forecast.as_deref(), Some("$2.72"));
    }

    #[tokio::test]
    async fn dividends_for_date_reads_the_nested_calendar_key() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/calendar/dividends")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": {
                        "calendar": {
                            "rows": [{
                                "symbol": "CDW",
                                "dividend_Ex_Date": "8/25/2026",
                                "dividend_Rate": 0.63
                            }]
                        }
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let rows = test_client(&server.url())
            .dividends_for_date("2026-08-25")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].dividend_rate, Some(0.63));
    }

    #[tokio::test]
    async fn splits_for_date_returns_empty_when_no_rows() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/calendar/splits")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({"data": {"rows": null}}).to_string())
            .create_async()
            .await;

        let rows = test_client(&server.url())
            .splits_for_date("2026-08-25")
            .await
            .unwrap();
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn ipos_for_month_tags_each_row_by_deal_status() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/ipo/calendar")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({
                    "data": {
                        "priced": {"rows": [{"proposedTickerSymbol": "LYNX", "pricedDate": "8/19/2026"}]},
                        "upcoming": {"upcomingTable": {"rows": [{"proposedTickerSymbol": "PTT", "expectedPriceDate": "9/08/2026"}]}},
                        "filed": {"rows": []},
                        "withdrawn": {"rows": []}
                    }
                })
                .to_string(),
            )
            .create_async()
            .await;

        let rows = test_client(&server.url())
            .ipos_for_month("2026-08")
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "priced");
        assert_eq!(rows[0].1.proposed_ticker_symbol.as_deref(), Some("LYNX"));
        assert_eq!(rows[1].0, "expected");
        assert_eq!(rows[1].1.proposed_ticker_symbol.as_deref(), Some("PTT"));
    }

    #[tokio::test]
    async fn body_r_code_other_than_200_is_an_error_with_its_message() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/calendar/earnings")
            .match_query(mockito::Matcher::Any)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(include_str!(
                "../../../../../tests/fixtures/nasdaq/earnings_bad_date.json"
            ))
            .create_async()
            .await;

        let err = test_client(&server.url())
            .earnings_for_date("bogus")
            .await
            .unwrap_err();
        match err {
            FinanceError::Provider { context, .. } => {
                assert!(context.contains("rCode 400"), "got {context}");
                assert!(
                    context.contains("Bad or No parameter bogus"),
                    "got {context}"
                );
            }
            other => panic!("expected Provider error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn non_2xx_status_maps_to_external_api_error() {
        let mut server = mockito::Server::new_async().await;
        let _m = server
            .mock("GET", "/calendar/earnings")
            .match_query(mockito::Matcher::Any)
            .with_status(503)
            .create_async()
            .await;

        let err = test_client(&server.url())
            .earnings_for_date("2026-08-25")
            .await
            .unwrap_err();
        assert!(matches!(err, FinanceError::ExternalApi { status: 503, .. }));
    }
}
