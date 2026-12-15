//! SEC EDGAR HTTP client with rate limiting and CIK caching.
//!
//! Provides access to EDGAR APIs: submissions, company facts, and full-text search.
//! Handles the SEC-required User-Agent header and 10 req/sec rate limit internally.

use super::endpoints as urls;
use super::search::EdgarSearchResultsDTO;
use super::submissions::EdgarSubmissionsDTO;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::{
    CompanyFacts, EdgarFilingIndex, EdgarSubmissions, FilingSearchFilters, FilingSearchResults,
};
use finance_query_base::providers::Provider;
use finance_query_base::support::rate_limiter::RateLimiter;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{debug, info};

/// EFTS ignores `size` and always serves pages of this many hits.
const SEARCH_PAGE: usize = 100;

/// One row of SEC's ticker reference file.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct CompanyTickerEntry {
    #[serde(rename = "cik_str")]
    pub cik: u64,
    pub ticker: String,
    pub title: String,
}

/// SEC's ticker-exchange file: `{"fields": [...], "data": [[cik, name, ticker, exchange], ...]}`.
#[derive(Debug, Deserialize)]
struct CompanyTickersExchangeResponse {
    data: Vec<(u64, String, String, Option<String>)>,
}

/// Builder for constructing an [`EdgarClient`].
///
/// The SEC requires all automated requests to include a User-Agent header
/// with a contact email address. This builder enforces that requirement.
pub(super) struct EdgarClientBuilder {
    email: String,
    app_name: String,
    timeout: Duration,
    origin: Option<Arc<str>>,
}

impl EdgarClientBuilder {
    /// Create a new builder with the required contact email.
    ///
    /// The email is included in the User-Agent header as required by SEC EDGAR.
    pub fn new(email: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            app_name: "finance-query".to_string(),
            timeout: Duration::from_secs(30),
            origin: None,
        }
    }

    /// Serve every SEC host from `origin`, without following redirects.
    pub fn origin(mut self, origin: Option<Arc<str>>) -> Self {
        self.origin = origin;
        self
    }

    /// Set the application name (default: "finance-query").
    pub fn app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = name.into();
        self
    }

    /// Set the HTTP request timeout (default: 30 seconds).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Build a standalone [`EdgarClient`] with its own rate limiter and CIK cache.
    ///
    /// Used by unit tests that construct clients directly. For the process-global
    /// singleton, use [`build_with_shared_state`](Self::build_with_shared_state).
    #[cfg(test)]
    pub fn build(self) -> Result<EdgarClient> {
        self.build_with_shared_state(
            Arc::new(RateLimiter::new(10.0)),
            Arc::new(RwLock::new(None)),
        )
    }

    /// Build using shared `Arc<RateLimiter>` and CIK cache from the singleton.
    ///
    /// The `reqwest::Client` is runtime-bound and must be rebuilt per request
    /// to avoid hyper `DispatchGone` errors across `#[tokio::test]` runtimes.
    /// The rate limiter and CIK cache persist across calls.
    pub(super) fn build_with_shared_state(
        self,
        rate_limiter: Arc<RateLimiter>,
        cik_cache: Arc<RwLock<Option<HashMap<String, u64>>>>,
    ) -> Result<EdgarClient> {
        let version = env!("CARGO_PKG_VERSION");
        let user_agent = format!("{}/{} ({})", self.app_name, version, self.email);

        let mut http = reqwest::Client::builder()
            .user_agent(&user_agent)
            .timeout(self.timeout);
        if self.origin.is_some() {
            http = http.redirect(reqwest::redirect::Policy::none());
        }

        Ok(EdgarClient {
            http: http.build()?,
            rate_limiter,
            cik_cache,
            origin: self.origin,
        })
    }
}

/// SEC EDGAR API client.
///
/// Handles rate limiting (10 req/sec) and CIK caching internally.
/// Constructed per-call via the singleton in [`super`], or standalone via
/// [`EdgarClientBuilder::build`] for tests.
pub(super) struct EdgarClient {
    http: reqwest::Client,
    rate_limiter: Arc<RateLimiter>,
    cik_cache: Arc<RwLock<Option<HashMap<String, u64>>>>,
    origin: Option<Arc<str>>,
}

impl EdgarClient {
    /// Make a rate-limited GET request to an EDGAR endpoint.
    async fn get(&self, url: &str) -> Result<reqwest::Response> {
        let url = urls::resolve(self.origin.as_deref(), url)?;
        self.rate_limiter.acquire().await;
        debug!(target: log_target!(), "EDGAR GET {}", url);
        let response = self.http.get(&*url).send().await?;

        let status = response.status();
        if !status.is_success() {
            return Err(Self::map_status(status.as_u16(), &url));
        }
        Ok(response)
    }

    /// Fetch an arbitrary EDGAR archive document as bytes.
    ///
    /// Used for the filed XML (Forms 3/4/5, 13F information tables), which the
    /// JSON APIs only point at rather than serve.
    pub async fn get_document(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self.get(url).await?.bytes().await?.to_vec())
    }

    /// Make a rate-limited GET request with query parameters.
    async fn get_with_params<T: serde::Serialize + ?Sized>(
        &self,
        url: &str,
        params: &T,
    ) -> Result<reqwest::Response> {
        let url = urls::resolve(self.origin.as_deref(), url)?;
        self.rate_limiter.acquire().await;
        debug!(target: log_target!(), "EDGAR GET {} (with params)", url);
        let response = self.http.get(&*url).query(params).send().await?;

        let status = response.status();
        if !status.is_success() {
            return Err(Self::map_status(status.as_u16(), &url));
        }
        Ok(response)
    }

    fn map_status(status: u16, url: &str) -> FinanceError {
        match status {
            403 => FinanceError::authentication_failed(format!(
                    "EDGAR returned 403 Forbidden for {}. Ensure User-Agent includes a valid contact email.",
                    url
                )).with_provider(Provider::Edgar),
            404 => FinanceError::not_found(format!("EDGAR resource not found: {}", url)),
            429 => FinanceError::rate_limited(Some(Duration::from_secs(1))).with_provider(Provider::Edgar),
            status @ 500.. => FinanceError::server(status, format!("EDGAR server error for {}", url)).with_provider(Provider::Edgar),
            _ => FinanceError::provider_error(Provider::Edgar, format!("unexpected status {} for {}", status, url)),
        }
    }

    // ========================================================================
    // CIK Resolution
    // ========================================================================

    /// Resolve a ticker symbol to its SEC CIK number.
    ///
    /// The ticker-to-CIK mapping is fetched once and cached for the lifetime
    /// of this client. Lookups are case-insensitive.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::edgar;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// edgar::init("user@example.com")?;
    /// let cik = edgar::resolve_cik("AAPL").await?;
    /// assert_eq!(cik, 320193);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn resolve_cik(&self, symbol: &str) -> Result<u64> {
        self.ensure_cik_map_loaded().await?;
        let cache = self.cik_cache.read().await;
        let map = cache.as_ref().unwrap();
        map.get(&symbol.to_uppercase()).copied().ok_or_else(|| {
            FinanceError::symbol_not_found(symbol, "Symbol not found in SEC EDGAR CIK database")
        })
    }

    /// Ensure the CIK map is loaded (double-checked locking).
    async fn ensure_cik_map_loaded(&self) -> Result<()> {
        // Quick read check
        {
            let cache = self.cik_cache.read().await;
            if cache.is_some() {
                return Ok(());
            }
        }

        // Acquire write lock
        let mut cache = self.cik_cache.write().await;

        // Double-check (another task may have loaded while we waited)
        if cache.is_some() {
            return Ok(());
        }

        // Fetch the full mapping
        let response = self.get(urls::COMPANY_TICKERS).await?;
        let json: serde_json::Value = response.json().await?;

        // Parse: {"0":{"cik_str":320193,"ticker":"AAPL","title":"Apple Inc"},...}
        let mut map = HashMap::new();
        if let Some(obj) = json.as_object() {
            for (_key, entry) in obj {
                if let (Some(ticker), Some(cik)) = (
                    entry.get("ticker").and_then(|t| t.as_str()),
                    entry.get("cik_str").and_then(|c| c.as_u64()).or_else(|| {
                        entry
                            .get("cik_str")
                            .and_then(|c| c.as_i64())
                            .map(|v| v as u64)
                    }),
                ) {
                    map.insert(ticker.to_uppercase(), cik);
                }
            }
        }

        info!(target: log_target!(), "Loaded {} ticker-to-CIK mappings from SEC EDGAR", map.len());
        *cache = Some(map);
        Ok(())
    }

    // ========================================================================
    // Ticker Reference Data
    // ========================================================================

    /// Fetch SEC's full ticker-to-company reference list.
    ///
    /// This is the same file [`resolve_cik`](Self::resolve_cik) caches from,
    /// fetched fresh here since this is a rare bulk-listing call rather than
    /// the per-symbol hot path.
    pub async fn company_tickers(&self) -> Result<Vec<CompanyTickerEntry>> {
        let response = self.get(urls::COMPANY_TICKERS).await?;
        let json: HashMap<String, CompanyTickerEntry> = response.json().await?;
        Ok(json.into_values().collect())
    }

    /// Fetch SEC's ticker-to-listing-exchange reference list.
    pub async fn company_tickers_exchange(&self) -> Result<HashMap<String, String>> {
        let response = self.get(urls::COMPANY_TICKERS_EXCHANGE).await?;
        let body: CompanyTickersExchangeResponse = response.json().await?;
        Ok(body
            .data
            .into_iter()
            .filter_map(|(_, _, ticker, exchange)| exchange.map(|e| (ticker, e)))
            .collect())
    }

    // ========================================================================
    // Submissions API
    // ========================================================================

    /// Fetch filing history and company metadata for a CIK.
    ///
    /// Returns the most recent ~1000 filings inline, with references to
    /// additional history files for older filings.
    pub async fn submissions(&self, cik: u64) -> Result<EdgarSubmissions> {
        let url = urls::submissions(cik);
        let response = self.get(&url).await?;
        Ok(response.json::<EdgarSubmissionsDTO>().await?.into())
    }

    // ========================================================================
    // Company Facts API
    // ========================================================================

    /// Fetch structured XBRL financial data for a CIK.
    ///
    /// Returns all extracted XBRL facts organized by taxonomy (us-gaap, ifrs, dei).
    /// This can be a large response (several MB for major companies).
    pub async fn company_facts(&self, cik: u64) -> Result<CompanyFacts> {
        let url = urls::company_facts(cik);
        let response = self.get(&url).await?;
        Ok(response.json().await?)
    }

    /// Fetch the filing index for a specific accession number.
    pub async fn filing_index(&self, accession_number: &str) -> Result<EdgarFilingIndex> {
        let (cik, accession_no_dashes) = super::accession_parts(accession_number)?;
        let url = urls::filing_index(&cik, &accession_no_dashes);
        let response = self.get(&url).await?;
        Ok(response.json().await?)
    }

    // ========================================================================
    // Full-Text Search
    // ========================================================================

    /// Search SEC EDGAR filings by text content.
    ///
    /// `filters` carries the form types, date range, `cik`, `limit` (default
    /// 100) and `offset`. EDGAR serves fixed pages of 100 hits, so a larger
    /// `limit` costs one request per page.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::{edgar, FilingSearchFilters, NaiveDate};
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// edgar::init("user@example.com")?;
    /// let results = edgar::search(
    ///     "artificial intelligence",
    ///     &FilingSearchFilters::default().forms(["10-K"]).from(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()).limit(100),
    /// ).await?;
    /// for hit in &results.hits {
    ///     println!("{}: {:?}", hit.form.as_deref().unwrap_or("?"), hit.company_names);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn search(
        &self,
        query: &str,
        filters: &FilingSearchFilters,
    ) -> Result<FilingSearchResults> {
        let limit = match filters.limit {
            Some(0) => {
                return Err(FinanceError::invalid_parameter(
                    "limit",
                    "must be at least 1",
                ));
            }
            Some(limit) => limit as usize,
            None => SEARCH_PAGE,
        };
        let mut params: Vec<(&str, String)> = vec![("q", query.to_string())];
        let has_date_filter = filters.start_date.is_some() || filters.end_date.is_some();
        params.extend(
            [
                filters.forms.as_ref().map(|f| ("forms", f.join(","))),
                has_date_filter.then(|| ("dateRange", "custom".to_string())),
                filters.start_date.map(|s| ("startdt", s.to_string())),
                filters.end_date.map(|e| ("enddt", e.to_string())),
                filters.cik.map(|cik| ("ciks", format!("{cik:010}"))),
            ]
            .into_iter()
            .flatten(),
        );

        let mut from = filters.offset.unwrap_or(0) as usize;
        let mut hits = Vec::new();
        let mut total = None;
        loop {
            let page_params: Vec<(&str, String)> = params
                .iter()
                .cloned()
                .chain([("from", from.to_string())])
                .collect();
            let page: FilingSearchResults = self
                .get_with_params(urls::FULL_TEXT_SEARCH, &page_params)
                .await?
                .json::<EdgarSearchResultsDTO>()
                .await?
                .into();
            total = total.or(page.total);
            let fetched = page.hits.len();
            hits.extend(page.hits);
            from += fetched;
            let exhausted = fetched < SEARCH_PAGE || total.is_some_and(|t| from as u64 >= t);
            if exhausted || hits.len() >= limit {
                break;
            }
        }
        hits.truncate(limit);
        Ok(init!(FilingSearchResults { hits, total }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_agent_format() {
        let client = EdgarClientBuilder::new("test@example.com")
            .app_name("test-app")
            .build()
            .unwrap();
        // Client was constructed successfully: User-Agent was set
        // (reqwest doesn't expose the User-Agent after construction,
        // so we verify indirectly via successful build)
        drop(client);
    }

    #[test]
    fn test_map_status_codes() {
        assert!(matches!(
            EdgarClient::map_status(403, "test"),
            FinanceError::AuthenticationFailed { .. }
        ));
        assert!(matches!(
            EdgarClient::map_status(404, "test"),
            FinanceError::SymbolNotFound { .. }
        ));
        assert!(matches!(
            EdgarClient::map_status(429, "test"),
            FinanceError::RateLimited { .. }
        ));
        assert!(matches!(
            EdgarClient::map_status(500, "test"),
            FinanceError::Server { .. }
        ));
    }

    #[test]
    fn test_cik_parsing() {
        let json = r#"{
            "0": {"cik_str": 320193, "ticker": "AAPL", "title": "Apple Inc"},
            "1": {"cik_str": 789019, "ticker": "MSFT", "title": "MICROSOFT CORP"}
        }"#;

        let parsed: serde_json::Value = serde_json::from_str(json).unwrap();
        let mut map = HashMap::new();
        if let Some(obj) = parsed.as_object() {
            for (_key, entry) in obj {
                if let (Some(ticker), Some(cik)) = (
                    entry.get("ticker").and_then(|t| t.as_str()),
                    entry.get("cik_str").and_then(|c| c.as_u64()),
                ) {
                    map.insert(ticker.to_uppercase(), cik);
                }
            }
        }

        assert_eq!(map.get("AAPL"), Some(&320193));
        assert_eq!(map.get("MSFT"), Some(&789019));
        assert_eq!(map.len(), 2);
    }

    #[tokio::test]
    async fn search_sends_the_cik_zero_padded() {
        let mut server = mockito::Server::new_async().await;
        let search = server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::UrlEncoded(
                "ciks".into(),
                "0000320193".into(),
            ))
            .with_body(r#"{"hits": {"hits": []}}"#)
            .create_async()
            .await;
        client_for(&server)
            .search("iphone", &FilingSearchFilters::default().cik(320193))
            .await
            .unwrap();

        search.assert_async().await;
    }

    fn search_page(count: usize, total: u64) -> String {
        let hits: Vec<_> = (0..count)
            .map(|i| serde_json::json!({"_id": format!("{i}:a.htm"), "_source": {"form": "10-K"}}))
            .collect();
        serde_json::json!({"hits": {"total": {"value": total}, "hits": hits}}).to_string()
    }

    async fn mock_search_page(
        server: &mut mockito::ServerGuard,
        from: &str,
        body: String,
    ) -> mockito::Mock {
        server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::UrlEncoded("from".into(), from.into()))
            .with_body(body)
            .expect(1)
            .create_async()
            .await
    }

    fn client_for(server: &mockito::ServerGuard) -> EdgarClient {
        EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn search_pages_until_the_limit_and_truncates() {
        let mut server = mockito::Server::new_async().await;
        let first = mock_search_page(&mut server, "0", search_page(100, 250)).await;
        let second = mock_search_page(&mut server, "100", search_page(100, 250)).await;

        let results = client_for(&server)
            .search("iphone", &FilingSearchFilters::default().limit(150))
            .await
            .unwrap();

        assert_eq!(results.hits.len(), 150);
        assert_eq!(results.total, Some(250));
        first.assert_async().await;
        second.assert_async().await;
    }

    #[tokio::test]
    async fn search_truncates_a_single_page_to_a_small_limit() {
        let mut server = mockito::Server::new_async().await;
        let page = mock_search_page(&mut server, "20", search_page(100, 500)).await;

        let results = client_for(&server)
            .search(
                "iphone",
                &FilingSearchFilters::default().limit(5).offset(20),
            )
            .await
            .unwrap();

        assert_eq!(results.hits.len(), 5);
        page.assert_async().await;
    }

    #[tokio::test]
    async fn search_stops_at_the_last_page() {
        let mut server = mockito::Server::new_async().await;
        let page = mock_search_page(&mut server, "0", search_page(24, 24)).await;

        let results = client_for(&server)
            .search("iphone", &FilingSearchFilters::default().limit(500))
            .await
            .unwrap();

        assert_eq!(results.hits.len(), 24);
        page.assert_async().await;
    }

    #[tokio::test]
    async fn search_rejects_a_zero_limit() {
        let server = mockito::Server::new_async().await;
        let result = client_for(&server)
            .search("iphone", &FilingSearchFilters::default().limit(0))
            .await;
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_edgar_resolve_cik() {
        let client = EdgarClientBuilder::new("test@example.com").build().unwrap();
        let cik = client.resolve_cik("AAPL").await.unwrap();
        assert_eq!(cik, 320193);
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_edgar_submissions() {
        let client = EdgarClientBuilder::new("test@example.com").build().unwrap();
        let submissions = client.submissions(320193).await.unwrap();
        assert_eq!(submissions.name.as_deref(), Some("Apple Inc."));
        assert!(submissions.filings.is_some());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_edgar_company_facts() {
        let client = EdgarClientBuilder::new("test@example.com").build().unwrap();
        let facts = client.company_facts(320193).await.unwrap();
        assert!(facts.us_gaap().is_some());
        assert!(facts.entity_name.is_some());
    }

    #[tokio::test]
    #[ignore = "requires network access"]
    async fn test_edgar_search() {
        let client = EdgarClientBuilder::new("test@example.com").build().unwrap();
        let results = client
            .search(
                "artificial intelligence",
                &FilingSearchFilters::default().forms(["10-K"]),
            )
            .await
            .unwrap();
        assert!(!results.hits.is_empty());
        assert!(results.total.is_some());
    }
}
