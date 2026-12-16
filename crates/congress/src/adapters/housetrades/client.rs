//! House Clerk Financial Disclosure HTTP client.
//!
//! `disclosures-clerk.house.gov` serves two kinds of resources without
//! credentials: a per-year bulk archive (`{year}FD.zip`, containing an index
//! of every filing that year) and one PDF per filing (`ptr-pdfs/{year}/{doc_id}.pdf`).
//! There is no per-symbol or per-filing-type query endpoint, and no structured
//! per-filing data. Every individual disclosure is a PDF, so the index is
//! only ever used to find which filings to open.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::debug;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{encode_path_segment, keyless_http_client, status_error};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const HOUSE_BASE: &str = "https://disclosures-clerk.house.gov";

const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_PDF_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct HouseTradesClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl HouseTradesClient {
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

    /// Fetch the bulk ZIP archive for one filing year (index + no documents;
    /// individual filings are fetched separately by doc id).
    pub(super) async fn fetch_year_archive(&self, year: i32) -> Result<Vec<u8>> {
        self.limiter.acquire().await;
        let url = format!("{}/public_disc/financial-pdfs/{year}FD.zip", self.base_url);
        debug!(target: log_target!(), "House disclosures request: {year}FD.zip");
        self.fetch_bytes(&url, MAX_ARCHIVE_BYTES).await
    }

    pub(super) async fn fetch_filing_pdf(&self, year: i32, doc_id: &str) -> Result<Vec<u8>> {
        self.limiter.acquire().await;
        let url = format!(
            "{}/public_disc/ptr-pdfs/{year}/{}.pdf",
            self.base_url,
            encode_path_segment(doc_id)
        );
        debug!(target: log_target!(), "House disclosures request: ptr-pdfs/{year}/{doc_id}.pdf");
        self.fetch_bytes(&url, MAX_PDF_BYTES).await
    }

    async fn fetch_bytes(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        let mut resp = self.http.get(url).send().await?;
        let status = resp.status();
        if status == StatusCode::NOT_FOUND {
            return Err(FinanceError::not_found(format!("no House filing at {url}")));
        }
        if !status.is_success() {
            return Err(status_error(Provider::CongressTrades, status));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if body.len() + chunk.len() > limit {
                return Err(FinanceError::response_structure(
                    "housetrades.download",
                    format!("House disclosure download exceeds {limit} bytes"),
                ));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(base_url: &str) -> HouseTradesClient {
        HouseTradesClient::new(
            Duration::from_secs(5),
            Arc::new(RateLimiter::new(100.0)),
            base_url,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_download_past_the_limit_is_an_error() {
        let mut server = mockito::Server::new_async().await;
        let _mock = server
            .mock("GET", "/f")
            .with_body("abcde")
            .create_async()
            .await;
        let client = client(&server.url());
        let url = format!("{}/f", server.url());
        assert_eq!(client.fetch_bytes(&url, 5).await.unwrap(), b"abcde");
        assert!(client.fetch_bytes(&url, 4).await.is_err());
    }

    #[tokio::test]
    async fn the_doc_id_stays_in_one_path_segment() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/public_disc/ptr-pdfs/2024/..%2F..%2Fx%3Fy.pdf")
            .with_body("%PDF")
            .create_async()
            .await;
        client(&server.url())
            .fetch_filing_pdf(2024, "../../x?y")
            .await
            .unwrap();
        mock.assert_async().await;
    }
}
