//! SEC EDGAR HTTP client with rate limiting and CIK caching.
//!
//! Provides access to EDGAR APIs: submissions, company facts, and full-text search.
//! Handles the SEC-required User-Agent header and 10 req/sec rate limit internally.

use super::cik_map::{CikCache, CikMap, TickerFile};
use super::endpoints as urls;
use super::pace::Pace;
use super::search::EdgarSearchResultsDTO;
use super::submissions::{EdgarFilingsPageDTO, EdgarSubmissionsDTO};
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::{
    CompanyFacts, EdgarFiling, EdgarFilingIndex, EdgarSubmissions, FilingSearchFilters,
    FilingSearchResults,
};
use finance_query_base::providers::Provider;
use serde::Deserialize;
use serde::de::IgnoredAny;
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

/// One row of SEC's ticker reference file.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CompanyTickerEntry {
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
    Unreadable(IgnoredAny),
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

/// SEC's fund ticker file: `{"fields": [...], "data": [[cik, series, class, ticker], ...]}`.
#[derive(Debug, Deserialize)]
struct FundTickersResponse {
    data: Vec<(u64, IgnoredAny, IgnoredAny, Option<String>)>,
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

    /// Build a standalone [`EdgarClient`] with its own pace and CIK cache.
    ///
    /// Used by unit tests that construct clients directly. For the process-global
    /// singleton, use [`build_with_shared_state`](Self::build_with_shared_state).
    #[cfg(test)]
    pub fn build(self) -> Result<EdgarClient> {
        self.build_with_shared_state(Arc::new(Pace::new(60_000)), CikCache::default())
    }

    /// Build using the shared pace and CIK cache from the singleton.
    ///
    /// The `reqwest::Client` is runtime-bound and must be rebuilt per request
    /// to avoid hyper `DispatchGone` errors across `#[tokio::test]` runtimes.
    /// The pace and CIK cache persist across calls.
    pub(super) fn build_with_shared_state(
        self,
        pace: Arc<Pace>,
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
            pace,
            cik_cache,
            origin: self.origin,
        })
    }
}

/// SEC EDGAR API client.
///
/// Paces requests (10 per second) and caches CIKs internally.
/// Constructed per-call via the singleton in [`super`], or standalone via
/// [`EdgarClientBuilder::build`] for tests.
pub(crate) struct EdgarClient {
    http: reqwest::Client,
    pace: Arc<Pace>,
    cik_cache: CikCache,
    origin: Option<Arc<str>>,
}

impl EdgarClient {
    /// Make a rate-limited GET request to an EDGAR endpoint.
    async fn get(&self, url: &str) -> Result<reqwest::Response> {
        let url = urls::resolve(self.origin.as_deref(), url)?;
        debug!(target: log_target!(), "EDGAR GET {}", url);
        self.send(self.http.get(&*url), &url).await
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
        debug!(target: log_target!(), "EDGAR GET {} (with params)", url);
        self.send(self.http.get(&*url).query(params), &url).await
    }

    async fn send(&self, request: reqwest::RequestBuilder, url: &str) -> Result<reqwest::Response> {
        self.pace.acquire().await?;
        let checked = Self::check_status(request.send().await?, url).await;
        // Push-back from an overridden origin says nothing about SEC's own limit.
        if self.origin.is_none() {
            Self::note_answer(&self.pace, &checked);
        }
        checked
    }

    fn note_answer<T>(pace: &Pace, answer: &Result<T>) {
        match answer {
            Err(FinanceError::RateLimited { retry_after, .. }) => {
                pace.refused(retry_after.unwrap_or_default());
            }
            _ => pace.answered(),
        }
    }

    async fn check_status(response: reqwest::Response, url: &str) -> Result<reqwest::Response> {
        match response.status().as_u16() {
            200..=299 => Ok(response),
            403 => Err(Self::map_forbidden(&response.text().await?, url)),
            429 => Err(FinanceError::rate_limited(Some(retry_after(&response)))
                .with_provider(Provider::Edgar)),
            status => Err(Self::map_status(status, url)),
        }
    }

    /// SEC answers an undeclared User-Agent, a request-rate block and a path
    /// missing from parts of its archive all with 403. Only the rate block's
    /// heading tells it apart.
    fn map_forbidden(body: &str, url: &str) -> FinanceError {
        if body.contains("Your request rate has exceeded") {
            return FinanceError::rate_limited(Some(RATE_BLOCK)).with_provider(Provider::Edgar);
        }
        FinanceError::authentication_failed(format!(
            "EDGAR returned 403 Forbidden for {url}. SEC has no such file there, or it rejected the contact email in the User-Agent"
        ))
        .with_provider(Provider::Edgar)
    }

    fn map_status(status: u16, url: &str) -> FinanceError {
        match status {
            404 => FinanceError::not_found(format!("EDGAR resource not found: {}", url)),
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
    /// a symbol misses a copy older than a day. A symbol that is no company's is
    /// looked up among SEC's fund tickers. Lookups ignore case and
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
        for file in [TickerFile::Companies, TickerFile::Funds] {
            if let Some(cik) = self.look_up(symbol, file).await? {
                return Ok(cik);
            }
        }
        Err(FinanceError::symbol_not_found(
            symbol,
            "Symbol not found in SEC EDGAR CIK database",
        ))
    }

    async fn look_up(&self, symbol: &str, file: TickerFile) -> Result<Option<u64>> {
        let cached = self
            .cik_cache
            .of(file)
            .read()
            .await
            .as_ref()
            .map(|map| (map.get(symbol), map.is_stale(), map.loaded_at));
        match cached {
            Some((Some(cik), _, _)) => Ok(Some(cik)),
            Some((None, false, _)) => Ok(None),
            Some((None, true, loaded_at)) => {
                self.reload_cik_map(symbol, file, Some(loaded_at)).await
            }
            None => self.reload_cik_map(symbol, file, None).await,
        }
    }

    /// Refetch the map unless another task replaced the copy `seen` while this
    /// one waited for the lock, then look `symbol` up in the current copy.
    async fn reload_cik_map(
        &self,
        symbol: &str,
        file: TickerFile,
        seen: Option<SystemTime>,
    ) -> Result<Option<u64>> {
        let mut cache = self.cik_cache.of(file).write().await;
        if cache.as_ref().map(|map| map.loaded_at) == seen {
            *cache = Some(self.fetch_cik_map(file).await?);
        }
        Ok(cache.as_ref().and_then(|map| map.get(symbol)))
    }

    async fn fetch_cik_map(&self, file: TickerFile) -> Result<CikMap> {
        let tickers: Vec<(String, u64)> = match file {
            TickerFile::Companies => self
                .company_tickers()
                .await?
                .into_iter()
                .map(|e| (e.ticker, e.cik))
                .collect(),
            TickerFile::Funds => {
                let body: FundTickersResponse = self.get(urls::FUND_TICKERS).await?.json().await?;
                body.data
                    .into_iter()
                    .filter_map(|(cik, _, _, ticker)| Some((ticker?, cik)))
                    .collect()
            }
        };
        let map = CikMap::new(tickers, SystemTime::now());
        info!(target: log_target!(), "Loaded {} ticker-to-CIK mappings from SEC EDGAR ({:?})", map.len(), file);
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

    /// Fetch one of `cik`'s older filing pages, by the name its submissions give it.
    pub(super) async fn older_filings(&self, cik: u64, name: &str) -> Result<Vec<EdgarFiling>> {
        let response = self.get(&urls::submissions_page(name)).await?;
        Ok(response
            .json::<EdgarFilingsPageDTO>()
            .await?
            .into_filings(cik))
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
    /// [`FinanceError::InvalidParameter`]; a failed page fails the call.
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

/// How long a 429 asks callers to wait, a second when it doesn't say.
fn retry_after(response: &reqwest::Response) -> Duration {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok()?.trim().parse().ok())
        .map_or(Duration::from_secs(1), Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::super::cik_map::CikMaps;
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

    #[tokio::test]
    async fn a_429_passes_on_the_wait_sec_asks_for() {
        for (header, expected) in [(Some("7"), 7), (Some("soon"), 1), (None, 1)] {
            let mut server = mockito::Server::new_async().await;
            let mut mock = server
                .mock("GET", "/files/company_tickers.json")
                .with_status(429);
            if let Some(value) = header {
                mock = mock.with_header("retry-after", value);
            }
            mock.create_async().await;

            let error = client_for(&server).resolve_cik("AAPL").await.unwrap_err();

            assert_eq!(error.retry_after(), Some(Duration::from_secs(expected)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_rate_block_holds_later_requests_and_other_errors_do_not() {
        let pace = Pace::new(600);
        EdgarClient::note_answer(&pace, &Err::<(), _>(FinanceError::not_found("gone")));
        assert!(pace.acquire().await.is_ok());

        let block = FinanceError::rate_limited(Some(RATE_BLOCK));
        EdgarClient::note_answer(&pace, &Err::<(), _>(block));
        assert!(matches!(
            pace.acquire().await,
            Err(FinanceError::RateLimited { .. })
        ));
    }

    #[test]
    fn a_403_says_the_file_may_not_exist() {
        let error = EdgarClient::map_forbidden("<html></html>", "https://www.sec.gov/x.idx");
        let message = error.to_string();
        assert!(message.contains("https://www.sec.gov/x.idx"), "{message}");
        assert!(message.contains("no such file"), "{message}");
        assert!(message.contains("contact email"), "{message}");
    }

    #[test]
    fn test_map_status_codes() {
        assert!(matches!(
            EdgarClient::map_status(404, "test"),
            FinanceError::SymbolNotFound { .. }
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

    fn mock_funds(server: &mut mockito::ServerGuard, rows: &str) -> mockito::Mock {
        let body = format!(r#"{{"data":[{rows}],"fields":["cik","seriesId","classId","symbol"]}}"#);
        server
            .mock("GET", "/files/company_tickers_mf.json")
            .with_body(body)
    }

    fn client_with_map(server: &mockito::ServerGuard, age: Duration) -> EdgarClient {
        let map = CikMap::new([("OLD".to_string(), 1)], SystemTime::now() - age);
        EdgarClientBuilder::new("test@example.com")
            .origin(Some(server.url().into()))
            .build_with_shared_state(
                Arc::new(Pace::new(60_000)),
                Arc::new(CikMaps {
                    companies: tokio::sync::RwLock::new(Some(map)),
                    ..Default::default()
                }),
            )
            .unwrap()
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
        mock_funds(&mut server, "").create_async().await;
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
        mock_funds(&mut server, "").create_async().await;
        let client = client_with_map(&server, Duration::from_secs(60));

        assert!(matches!(
            client.resolve_cik("NEW").await,
            Err(FinanceError::SymbolNotFound { .. })
        ));
        assert_eq!(client.resolve_cik("old").await.unwrap(), 1);
        tickers.assert_async().await;
    }

    #[tokio::test]
    async fn a_fund_ticker_resolves_to_its_trust_and_a_company_wins() {
        let mut server = mockito::Server::new_async().await;
        let funds = mock_funds(
            &mut server,
            r#"[2110,"S000009184","C000024954","LACAX"],[9,"S1","C1","OLD"],[3,"S2","C2",null]"#,
        )
        .expect(1)
        .create_async()
        .await;
        let client = client_with_map(&server, Duration::from_secs(60));

        assert_eq!(client.resolve_cik("OLD").await.unwrap(), 1);
        assert_eq!(client.resolve_cik("lacax").await.unwrap(), 2110);
        assert_eq!(client.resolve_cik("LACAX").await.unwrap(), 2110);
        funds.assert_async().await;
    }

    #[tokio::test]
    async fn a_fund_list_that_fails_is_not_reported_as_an_unknown_symbol() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/files/company_tickers_mf.json")
            .with_status(503)
            .create_async()
            .await;
        let client = client_with_map(&server, Duration::from_secs(60));

        let error = client.resolve_cik("LACAX").await.unwrap_err();
        assert!(!error.is_not_found(), "{error:?}");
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
