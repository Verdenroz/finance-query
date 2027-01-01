//! US Treasury FiscalData HTTP client.
//!
//! Keyless and unauthenticated. Every dataset shares one query grammar
//! (`fields` / `filter` / `sort` / `page[size]`), so one request method covers
//! all of them.

use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use tracing::{debug, warn};

use futures::stream::{StreamExt, TryStreamExt};

use super::models::{FiscalError, FiscalMeta, FiscalResponse, FiscalRow};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use finance_query_base::support::common::{encode_path_segment, keyless_http_client, status_error};
use finance_query_base::support::rate_limiter::RateLimiter;

pub(super) const FISCALDATA_ORIGIN: &str = "https://api.fiscaldata.treasury.gov";
pub(super) const FISCALDATA_PATH: &str = "/services/api/fiscal_service";

/// FiscalData's documented maximum page size.
const PAGE_SIZE: u32 = 10_000;

/// Pages fetched at once once the page count is known. Small enough that a
/// mis-specified filter cannot burst the shared token bucket.
const MAX_CONCURRENT_PAGES: usize = 4;

/// Cap on pages walked for one series: 50k observations is far beyond any
/// dataset the curated series cover, and stops a mis-specified filter from
/// turning into an unbounded crawl.
const MAX_PAGES: u32 = 5;

/// Newest first at the wire, so a series past [`MAX_PAGES`] loses its oldest
/// rows.
const SERIES_SORT: &str = const_format::concatcp!("-", DATE_FIELD);

/// The date column every FiscalData dataset keys its rows by.
pub(super) const DATE_FIELD: &str = "record_date";

/// A dataset query: which dataset, which value column, and an optional
/// row filter for datasets that stack several series in one table.
#[derive(Debug, Clone)]
pub(super) struct SeriesQuery<'a> {
    pub dataset: &'a str,
    pub value_field: &'a str,
    pub filter: Option<&'a str>,
}

/// A raw dataset query: which dataset, which columns, how to order them, and
/// an optional row filter. [`SeriesQuery`] is the one-value-column special
/// case built on top of this.
#[derive(Debug, Clone)]
pub(super) struct RowQuery<'a> {
    pub dataset: &'a str,
    pub fields: &'a str,
    pub sort: &'a str,
    pub filter: Option<&'a str>,
    pub page_size: u32,
}

pub(super) struct FiscalDataClient {
    http: Client,
    limiter: Arc<RateLimiter>,
    base_url: String,
}

impl FiscalDataClient {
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

    /// Fetch the rows of `query`, oldest first, following pagination.
    ///
    /// At most [`MAX_PAGES`] pages of [`PAGE_SIZE`] rows (50,000) are read;
    /// a longer series keeps its newest 50,000 rows. Returns the rows together
    /// with the response `meta`, which self-describes the requested column
    /// (label and type).
    pub(super) async fn series(
        &self,
        query: &SeriesQuery<'_>,
    ) -> Result<(Vec<FiscalRow>, FiscalMeta)> {
        let fields = format!("{DATE_FIELD},{}", query.value_field);
        let (mut rows, meta) = self
            .rows(
                &RowQuery {
                    dataset: query.dataset,
                    fields: &fields,
                    sort: SERIES_SORT,
                    filter: query.filter,
                    page_size: PAGE_SIZE,
                },
                MAX_PAGES,
            )
            .await?;

        if meta.total_pages.is_some_and(|pages| pages > MAX_PAGES) {
            warn!(target: log_target!(),
                "FiscalData series {}/{} has {} pages; oldest dropped past {MAX_PAGES}",
                query.dataset,
                query.value_field,
                meta.total_pages.unwrap_or_default()
            );
        }

        if rows.is_empty() {
            return Err(FinanceError::symbol_not_found(
                format!("{}/{}", query.dataset, query.value_field),
                "FiscalData returned no rows for this dataset/filter combination",
            ));
        }
        rows.reverse();
        Ok((rows, meta))
    }

    /// Fetch up to `max_pages` pages of `query`, in the order the API serves
    /// them.
    pub(super) async fn rows(
        &self,
        query: &RowQuery<'_>,
        max_pages: u32,
    ) -> Result<(Vec<FiscalRow>, FiscalMeta)> {
        // Page 1 self-reports the page count, so the rest are independent and
        // knowable up front. No reason to walk them one round trip at a time.
        let mut first = self.page(query, 1).await?;
        let total_pages = first.meta.total_pages.unwrap_or(1).min(max_pages);

        let mut rows = std::mem::take(&mut first.data);
        if !rows.is_empty() && total_pages > 1 {
            // `buffered` preserves input order, so the pages reassemble in
            // sort order however the responses interleave.
            let rest: Vec<FiscalResponse> = futures::stream::iter(2..=total_pages)
                .map(|page| self.page(query, page))
                .buffered(MAX_CONCURRENT_PAGES)
                .try_collect()
                .await?;
            rows.extend(rest.into_iter().flat_map(|page| page.data));
        }
        Ok((rows, first.meta))
    }

    /// Fetch one page of `query`. The rate limiter still paces every call, so
    /// concurrency here never outruns the token bucket.
    async fn page(&self, query: &RowQuery<'_>, page: u32) -> Result<FiscalResponse> {
        self.limiter.acquire().await;

        let url = dataset_url(&self.base_url, query.dataset);
        let page_str = page.to_string();
        let size_str = query.page_size.to_string();
        let mut params: Vec<(&str, &str)> = vec![
            ("format", "json"),
            ("fields", query.fields),
            ("sort", query.sort),
            ("page[size]", &size_str),
            ("page[number]", &page_str),
        ];
        if let Some(filter) = query.filter {
            params.push(("filter", filter));
        }

        debug!(target: log_target!(), "FiscalData request: {url} page {page}");
        let resp = self.http.get(&url).query(&params).send().await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;

        if !status.is_success() {
            return Err(Self::map_error(status, &bytes, query));
        }

        serde_json::from_slice(&bytes).map_err(|e| {
            FinanceError::response_structure(
                "fiscaldata.response",
                format!("unrecognised FiscalData envelope: {e}"),
            )
        })
    }

    /// Map a non-2xx response, preferring the API's own explanation of what
    /// was wrong with the query over a bare status code.
    fn map_error(status: StatusCode, body: &[u8], query: &RowQuery<'_>) -> FinanceError {
        // Checked before the body: a throttled or unknown-dataset response
        // carries no useful explanation of the query.
        if status == StatusCode::TOO_MANY_REQUESTS {
            return status_error(Provider::FiscalData, status);
        }
        if status == StatusCode::NOT_FOUND {
            return FinanceError::symbol_not_found(query.dataset, "no such FiscalData dataset");
        }
        if let Ok(err) = serde_json::from_slice::<FiscalError>(body)
            && let Some(detail) = err.describe()
        {
            let context = format!("{} [{}]: {detail}", query.dataset, query.fields);
            if status.is_server_error() {
                return FinanceError::server(status.as_u16(), context)
                    .with_provider(Provider::FiscalData);
            }
            if status == StatusCode::BAD_REQUEST && err.blames_the_query() {
                return FinanceError::invalid_parameter("series_id", context);
            }
            return FinanceError::provider_error(Provider::FiscalData, context);
        }
        status_error(Provider::FiscalData, status)
    }
}

fn dataset_url(base_url: &str, dataset: &str) -> String {
    let path: Vec<_> = dataset.split('/').map(encode_path_segment).collect();
    format!("{base_url}/{}", path.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataset_url_keeps_the_dataset_path() {
        assert_eq!(
            dataset_url("https://x.test/api", "v2/accounting/od/debt_to_penny"),
            "https://x.test/api/v2/accounting/od/debt_to_penny"
        );
    }

    #[test]
    fn dataset_url_cannot_leave_the_api_path_or_add_a_query() {
        let url = dataset_url("https://x.test/api", "../../v1/x?y=z#f");
        let parsed = reqwest::Url::parse(&url).unwrap();
        assert!(parsed.path().starts_with("/api/"), "{url}");
        assert_eq!(parsed.query(), None);
        assert_eq!(parsed.fragment(), None);
    }
}
