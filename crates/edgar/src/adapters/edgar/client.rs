//! SEC EDGAR HTTP client with rate limiting and CIK caching.
//!
//! Provides access to EDGAR APIs: submissions, company facts, and full-text search.
//! Handles the SEC-required User-Agent header and 10 req/sec rate limit internally.

use super::cik_map::{CikCache, CikMap};
use super::endpoints as urls;
use super::search::EdgarSearchResultsDTO;
use super::submissions::EdgarSubmissionsDTO;
use chrono::NaiveDate;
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
use std::time::{Duration, SystemTime};
use tracing::{debug, info};

/// SEC blocks a client that exceeds its request rate for ten minutes.
const RATE_BLOCK: Duration = Duration::from_secs(600);

/// EFTS ignores `size` and always serves pages of this many hits.
const SEARCH_PAGE: usize = 100;

/// EFTS serves no hit past this position, whatever `from` asks for.
const SEARCH_WINDOW: usize = 10_000;

/// First filing date EDGAR full-text search covers (SEC indexes filings from 2001).
const FULL_TEXT_SEARCH_START: NaiveDate = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();

/// One row of SEC's ticker reference file.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct CompanyTickerEntry {
    #[serde(rename = "cik_str")]
    pub cik: u64,
    pub ticker: String,
    pub title: String,
}

/// A row of the ticker file, kept only when it has every field.
#[derive(Deserialize)]
#[serde(untagged)]
enum TickerRow {
    Entry(CompanyTickerEntry),
    Unreadable(serde::de::IgnoredAny),
}

/// Read SEC's ticker file, dropping rows with a missing or null field.
fn read_ticker_rows(body: &[u8]) -> Result<Vec<CompanyTickerEntry>> {
    let rows: HashMap<String, TickerRow> = serde_json::from_slice(body)?;
    let total = rows.len();
    let entries: Vec<CompanyTickerEntry> = rows
        .into_values()
        .filter_map(|row| match row {
            TickerRow::Entry(entry) => Some(entry),
            TickerRow::Unreadable(_) => None,
        })
        .collect();
    if entries.is_empty() && total > 0 {
        return Err(FinanceError::response_structure(
            "company_tickers",
            "no row has a CIK, ticker and title",
        ));
    }
    Ok(entries)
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
            Arc::new(tokio::sync::RwLock::new(None)),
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
        cik_cache: CikCache,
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
    cik_cache: CikCache,
    origin: Option<Arc<str>>,
}

impl EdgarClient {
    /// Make a rate-limited GET request to an EDGAR endpoint.
    async fn get(&self, url: &str) -> Result<reqwest::Response> {
        let url = urls::resolve(self.origin.as_deref(), url)?;
        self.rate_limiter.acquire().await;
        debug!(target: log_target!(), "EDGAR GET {}", url);
        let response = self.http.get(&*url).send().await?;
        Self::check_status(response, &url).await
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
        Self::check_status(response, &url).await
    }

    async fn check_status(response: reqwest::Response, url: &str) -> Result<reqwest::Response> {
        match response.status().as_u16() {
            200..=299 => Ok(response),
            403 => Err(Self::map_forbidden(&response.text().await?, url)),
            status => Err(Self::map_status(status, url)),
        }
    }

    /// SEC answers both an undeclared User-Agent and a request-rate block with
    /// 403 and the same page title, so only the rate block's heading tells
    /// them apart.
    fn map_forbidden(body: &str, url: &str) -> FinanceError {
        if body.contains("Your request rate has exceeded") {
            return FinanceError::rate_limited(Some(RATE_BLOCK)).with_provider(Provider::Edgar);
        }
        FinanceError::authentication_failed(format!(
            "EDGAR returned 403 Forbidden for {url}. Ensure User-Agent includes a valid contact email."
        ))
        .with_provider(Provider::Edgar)
    }

    fn map_status(status: u16, url: &str) -> FinanceError {
        match status {
            404 => FinanceError::not_found(format!("EDGAR resource not found: {}", url)),
            429 => FinanceError::rate_limited(Some(Duration::from_secs(1)))
                .with_provider(Provider::Edgar),
            status @ 500.. => {
                FinanceError::server(status, format!("EDGAR server error for {}", url))
                    .with_provider(Provider::Edgar)
            }
            _ => FinanceError::provider_error(
                Provider::Edgar,
                format!("unexpected status {} for {}", status, url),
            ),
        }
    }

    // ========================================================================
    // CIK Resolution
    // ========================================================================

    /// Resolve a ticker symbol to its SEC CIK number.
    ///
    /// The ticker-to-CIK mapping is cached process-wide and refetched once when
    /// a symbol misses a copy older than a day. Lookups ignore case and
    /// share-class separators (`BRK-B`, `BRK.B`, `BRKB`).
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
        let symbol = finance_query_base::support::common::validate_symbol(symbol)?;
        let cached = self
            .cik_cache
            .read()
            .await
            .as_ref()
            .map(|map| (map.get(symbol), map.is_stale(), map.loaded_at));
        let cik = match cached {
            Some((Some(cik), _, _)) => Some(cik),
            Some((None, false, _)) => None,
            Some((None, true, loaded_at)) => self.reload_cik_map(symbol, Some(loaded_at)).await?,
            None => self.reload_cik_map(symbol, None).await?,
        };
        cik.ok_or_else(|| {
            FinanceError::symbol_not_found(symbol, "Symbol not found in SEC EDGAR CIK database")
        })
    }

    /// Refetch the map unless another task replaced the copy `seen` while this
    /// one waited for the lock, then look `symbol` up in the current copy.
    async fn reload_cik_map(&self, symbol: &str, seen: Option<SystemTime>) -> Result<Option<u64>> {
        let mut cache = self.cik_cache.write().await;
        if cache.as_ref().map(|map| map.loaded_at) == seen {
            *cache = Some(self.fetch_cik_map().await?);
        }
        Ok(cache.as_ref().and_then(|map| map.get(symbol)))
    }

    /// `symbol` as SEC's separator-free data files spell it (`BRKB` for
    /// `BRK.B`). A symbol with a separator needs a fresh ticker map, and the
    /// map's load error is returned when it cannot be fetched.
    pub(crate) async fn sec_file_symbol(&self, symbol: &str) -> Result<String> {
        let upper = symbol.trim().to_uppercase();
        if !upper.contains(['.', '/', '-']) {
            return Ok(upper);
        }
        let fresh = self
            .cik_cache
            .read()
            .await
            .as_ref()
            .filter(|map| !map.is_stale())
            .map(|map| map.sec_file_symbol(&upper));
        if let Some(spelled) = fresh {
            return Ok(spelled);
        }
        let mut cache = self.cik_cache.write().await;
        if cache.as_ref().is_none_or(CikMap::is_stale) {
            *cache = Some(self.fetch_cik_map().await?);
        }
        Ok(cache
            .as_ref()
            .map_or(upper.clone(), |map| map.sec_file_symbol(&upper)))
    }

    async fn fetch_cik_map(&self) -> Result<CikMap> {
        let body = self.get(urls::COMPANY_TICKERS).await?.bytes().await?;
        let map = CikMap::new(
            read_ticker_rows(&body)?
                .into_iter()
                .map(|e| (e.ticker, e.cik)),
            SystemTime::now(),
        );
        info!(target: log_target!(), "Loaded {} ticker-to-CIK mappings from SEC EDGAR", map.len());
        Ok(map)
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
        let body = self.get(urls::COMPANY_TICKERS).await?.bytes().await?;
        read_ticker_rows(&body)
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
        self.read_filing_index(&cik, &accession_no_dashes).await
    }

    /// The filing index under `cik`'s folder. An accession's prefix names
    /// whoever submitted it, often a filing agent with no folder of its own.
    pub(crate) async fn filing_index_under(
        &self,
        cik: u64,
        accession_number: &str,
    ) -> Result<EdgarFilingIndex> {
        let (_, accession_no_dashes) = super::accession_parts(accession_number)?;
        self.read_filing_index(&cik.to_string(), &accession_no_dashes)
            .await
    }

    async fn read_filing_index(
        &self,
        cik: &str,
        accession_no_dashes: &str,
    ) -> Result<EdgarFilingIndex> {
        let url = urls::filing_index(cik, accession_no_dashes);
        let body = self.get(&url).await?.bytes().await?;
        Ok(serde_json::from_slice(&body)?)
    }

    // ========================================================================
    // Full-Text Search
    // ========================================================================

    /// Search SEC EDGAR filings by text content.
    ///
    /// `filters` carries the form types, date range, `cik`, `limit` (default
    /// 100) and `offset`. EDGAR serves fixed pages of 100 hits, so a larger
    /// `limit` costs one request per page. EDGAR serves only the first 10,000
    /// hits, so a `limit` above 10,000 or an `offset` of 10,000 or more is an
    /// [`FinanceError::InvalidParameter`], as are a blank `query` and a `to`
    /// date before `from`; a missing `to` means today, or `from` when that is
    /// later. A failed page fails the call.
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
        if query.trim().is_empty() {
            return Err(FinanceError::invalid_parameter(
                "query",
                "must not be blank",
            ));
        }
        let limit = match filters.limit {
            Some(0) => {
                return Err(FinanceError::invalid_parameter(
                    "limit",
                    "must be at least 1",
                ));
            }
            Some(limit) if limit as usize > SEARCH_WINDOW => {
                return Err(FinanceError::invalid_parameter(
                    "limit",
                    format!("must be at most {SEARCH_WINDOW}"),
                ));
            }
            Some(limit) => limit as usize,
            None => SEARCH_PAGE,
        };
        let mut from = filters.offset.unwrap_or(0) as usize;
        if from >= SEARCH_WINDOW {
            return Err(FinanceError::invalid_parameter(
                "offset",
                format!("must be below {SEARCH_WINDOW}"),
            ));
        }
        // EFTS drops a custom range that is missing either bound.
        let range = (filters.start_date.is_some() || filters.end_date.is_some()).then(|| {
            let today = finance_query_base::support::calendar::new_york_date(chrono::Utc::now());
            let start = filters.start_date.unwrap_or(FULL_TEXT_SEARCH_START);
            (start, filters.end_date.unwrap_or(today.max(start)))
        });
        if let Some((start, end)) = range
            && start > end
        {
            return Err(FinanceError::invalid_parameter(
                "to",
                "must not be before `from`",
            ));
        }
        let mut params: Vec<(&str, String)> = vec![("q", query.to_string())];
        let dates = range.map(|(start, end)| {
            [
                ("dateRange", "custom".to_string()),
                ("startdt", start.to_string()),
                ("enddt", end.to_string()),
            ]
        });
        params.extend(filters.forms.as_ref().map(|f| ("forms", f.join(","))));
        params.extend(dates.into_iter().flatten());
        params.extend(filters.cik.map(|cik| ("ciks", format!("{cik:010}"))));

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
            let exhausted = fetched < SEARCH_PAGE
                || from >= SEARCH_WINDOW
                || total.is_none_or(|t| from as u64 >= t);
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
    fn a_ticker_row_with_a_null_field_is_dropped() {
        let rows = read_ticker_rows(
            br#"{"0":{"cik_str":320193,"ticker":"AAPL","title":"Apple Inc."},
                 "1":{"cik_str":1,"ticker":null,"title":"Nameless"},
                 "2":{"cik_str":2,"ticker":"T"}}"#,
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ticker, "AAPL");
    }

    #[test]
    fn a_ticker_file_with_no_readable_row_is_an_error() {
        for body in [&br#"{"0":{"ticker":null}}"#[..], b"[]", b"<html>"] {
            assert!(read_ticker_rows(body).is_err());
        }
    }

    #[test]
    fn a_rejected_user_agent_is_an_authentication_failure() {
        let page = include_str!("../../../../../tests/fixtures/edgar/forbidden_user_agent.html");
        assert!(matches!(
            EdgarClient::map_forbidden(page, "test"),
            FinanceError::AuthenticationFailed { .. }
        ));
    }

    #[test]
    fn a_user_agent_page_quoting_the_rate_guideline_is_still_an_authentication_failure() {
        let page = include_str!("../../../../../tests/fixtures/edgar/forbidden_user_agent.html")
            .replace(
                "</h1>",
                "</h1><p>Current guidelines limit each user to no more than 10 requests per second.</p>",
            );
        assert!(matches!(
            EdgarClient::map_forbidden(&page, "test"),
            FinanceError::AuthenticationFailed { .. }
        ));
    }

    #[test]
    fn a_request_rate_block_is_rate_limited() {
        let page = include_str!("../../../../../tests/fixtures/edgar/rate_limited.html");
        assert!(matches!(
            EdgarClient::map_forbidden(page, "test"),
            FinanceError::RateLimited { .. }
        ));
    }

    #[tokio::test]
    async fn a_403_reads_the_body_before_choosing_the_error() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/files/company_tickers.json")
            .with_status(403)
            .with_body(include_str!(
                "../../../../../tests/fixtures/edgar/rate_limited.html"
            ))
            .create_async()
            .await;

        let result = client_for(&server).resolve_cik("AAPL").await;
        assert!(
            matches!(result, Err(FinanceError::RateLimited { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn test_map_status_codes() {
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

    async fn search_dates(filters: FilingSearchFilters, start: &str, end: &str) {
        let mut server = mockito::Server::new_async().await;
        let search = server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("dateRange".into(), "custom".into()),
                mockito::Matcher::Regex(format!("startdt={start}")),
                mockito::Matcher::Regex(format!("enddt={end}")),
            ]))
            .with_body(r#"{"hits": {"hits": []}}"#)
            .create_async()
            .await;
        client_for(&server)
            .search("tariff", &filters)
            .await
            .unwrap();

        search.assert_async().await;
    }

    #[tokio::test]
    async fn search_with_only_an_end_date_starts_at_full_text_coverage() {
        let end = chrono::NaiveDate::from_ymd_opt(2015, 6, 1).unwrap();
        search_dates(
            FilingSearchFilters::default().to(end),
            "2001-01-01",
            "2015-06-01",
        )
        .await;
    }

    #[tokio::test]
    async fn search_with_only_a_start_date_ends_today() {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        search_dates(
            FilingSearchFilters::default().from(start),
            "2026-06-01",
            r"\d{4}-\d{2}-\d{2}",
        )
        .await;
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
    async fn search_rejects_a_reversed_range_without_a_request() {
        let mut server = mockito::Server::new_async().await;
        let any = server
            .mock("GET", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let day = |d| NaiveDate::from_ymd_opt(2024, 1, d).unwrap();
        let filters = FilingSearchFilters::default().from(day(31)).to(day(1));

        let result = client_for(&server).search("iphone", &filters).await;

        assert!(
            matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "to"),
            "{result:?}"
        );
        any.assert_async().await;
    }

    #[tokio::test]
    async fn a_future_start_without_an_end_searches_that_day() {
        let mut server = mockito::Server::new_async().await;
        let next_year = chrono::Utc::now().date_naive() + chrono::Days::new(365);
        let day = next_year.to_string();
        let page = server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("startdt".into(), day.clone()),
                mockito::Matcher::UrlEncoded("enddt".into(), day),
            ]))
            .with_body(search_page(0, 0))
            .expect(1)
            .create_async()
            .await;
        let filters = FilingSearchFilters::default().from(next_year);

        let result = client_for(&server).search("iphone", &filters).await;

        assert!(result.is_ok(), "{result:?}");
        page.assert_async().await;
    }

    #[tokio::test]
    async fn search_rejects_a_blank_query_without_a_request() {
        let mut server = mockito::Server::new_async().await;
        let any = server
            .mock("GET", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;

        let result = client_for(&server)
            .search("  ", &FilingSearchFilters::default())
            .await;

        assert!(
            matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "query"),
            "{result:?}"
        );
        any.assert_async().await;
    }

    #[tokio::test]
    async fn resolve_cik_rejects_a_blank_symbol_without_a_request() {
        let mut server = mockito::Server::new_async().await;
        let any = server
            .mock("GET", mockito::Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let client = client_for(&server);

        for symbol in ["", "  ", ".", ".."] {
            let result = client.resolve_cik(symbol).await;
            assert!(
                matches!(&result, Err(FinanceError::InvalidParameter { param, .. }) if param == "symbol"),
                "{symbol:?}: {result:?}"
            );
        }
        any.assert_async().await;
    }

    #[tokio::test]
    async fn search_rejects_a_limit_or_offset_past_the_window() {
        let server = mockito::Server::new_async().await;
        let client = client_for(&server);
        for filters in [
            FilingSearchFilters::default().limit(10_001),
            FilingSearchFilters::default().offset(10_000),
        ] {
            let result = client.search("iphone", &filters).await;
            assert!(
                matches!(result, Err(FinanceError::InvalidParameter { .. })),
                "{result:?}"
            );
        }
    }

    #[tokio::test]
    async fn search_requests_nothing_past_the_window() {
        let mut server = mockito::Server::new_async().await;
        let last = mock_search_page(&mut server, "9900", search_page(100, 10_000)).await;
        let past = server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::UrlEncoded("from".into(), "10000".into()))
            .expect(0)
            .create_async()
            .await;

        let results = client_for(&server)
            .search(
                "iphone",
                &FilingSearchFilters::default().offset(9_900).limit(500),
            )
            .await
            .unwrap();

        assert_eq!(results.hits.len(), 100);
        last.assert_async().await;
        past.assert_async().await;
    }

    #[tokio::test]
    async fn search_stops_when_the_total_is_missing() {
        let mut server = mockito::Server::new_async().await;
        let hits: Vec<_> = (0..100)
            .map(|i| serde_json::json!({"_id": format!("{i}:a.htm"), "_source": {}}))
            .collect();
        let first = mock_search_page(
            &mut server,
            "0",
            serde_json::json!({"hits": {"hits": hits}}).to_string(),
        )
        .await;
        let second = server
            .mock("GET", "/LATEST/search-index")
            .match_query(mockito::Matcher::UrlEncoded("from".into(), "100".into()))
            .expect(0)
            .create_async()
            .await;

        let results = client_for(&server)
            .search("iphone", &FilingSearchFilters::default().limit(500))
            .await
            .unwrap();

        assert_eq!(results.hits.len(), 100);
        first.assert_async().await;
        second.assert_async().await;
    }

    fn client_with_map(server: &mockito::ServerGuard, age: Duration) -> EdgarClient {
        let map = CikMap::new([("OLD".to_string(), 1)], SystemTime::now() - age);
        EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build_with_shared_state(
                Arc::new(RateLimiter::new(10.0)),
                Arc::new(tokio::sync::RwLock::new(Some(map))),
            )
            .unwrap()
    }

    #[tokio::test]
    async fn file_spelling_compacts_a_dashed_ticker_from_the_loaded_map() {
        let mut server = mockito::Server::new_async().await;
        let _tickers = server
            .mock("GET", "/files/company_tickers.json")
            .with_body(
                r#"{"0":{"cik_str":1067983,"ticker":"BRK-B","title":"Berkshire"},
                    "1":{"cik_str":1504461,"ticker":"NGL","title":"NGL Energy"}}"#,
            )
            .create_async()
            .await;
        let client = client_with_map(&server, Duration::from_secs(25 * 60 * 60));

        assert_eq!(client.sec_file_symbol("brk.b").await.unwrap(), "BRKB");
        assert_eq!(client.sec_file_symbol("NG.L").await.unwrap(), "NG.L");
    }

    #[tokio::test]
    async fn file_spelling_without_a_ticker_map_fails_for_a_separated_symbol() {
        let mut server = mockito::Server::new_async().await;
        let _tickers = server
            .mock("GET", "/files/company_tickers.json")
            .with_status(500)
            .create_async()
            .await;
        let client = EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build_with_shared_state(
                Arc::new(RateLimiter::new(10.0)),
                Arc::new(tokio::sync::RwLock::new(None)),
            )
            .unwrap();

        let err = client.sec_file_symbol("BRK.B").await.unwrap_err();
        assert!(err.is_retriable(), "{err:?}");
        assert_eq!(client.sec_file_symbol("aapl").await.unwrap(), "AAPL");
    }

    #[tokio::test]
    async fn a_miss_on_a_day_old_map_refetches_it_once() {
        let mut server = mockito::Server::new_async().await;
        let tickers = server
            .mock("GET", "/files/company_tickers.json")
            .with_body(r#"{"0":{"cik_str":2,"ticker":"NEW","title":"New Inc"}}"#)
            .expect(1)
            .create_async()
            .await;
        let client = client_with_map(&server, Duration::from_secs(25 * 60 * 60));

        assert_eq!(client.resolve_cik("NEW").await.unwrap(), 2);
        assert!(matches!(
            client.resolve_cik("MISSING").await,
            Err(FinanceError::SymbolNotFound { .. })
        ));
        tickers.assert_async().await;
    }

    #[tokio::test]
    async fn a_miss_on_a_fresh_map_does_not_refetch() {
        let mut server = mockito::Server::new_async().await;
        let tickers = server
            .mock("GET", "/files/company_tickers.json")
            .expect(0)
            .create_async()
            .await;
        let client = client_with_map(&server, Duration::from_secs(60));

        assert!(matches!(
            client.resolve_cik("NEW").await,
            Err(FinanceError::SymbolNotFound { .. })
        ));
        assert_eq!(client.resolve_cik("old").await.unwrap(), 1);
        tickers.assert_async().await;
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
