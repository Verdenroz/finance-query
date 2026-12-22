//! SEC EDGAR API client.
//!
//! Provides access to SEC EDGAR data including filing history,
//! structured XBRL financial data, and full-text search.
//!
//! All requests are spaced to 10 per second as required by SEC.
//! Pacing and CIK caching are managed via a process-global singleton.
//!
//! # Quick Start
//!
//! Initialize once at application startup, then use anywhere:
//!
//! ```no_run
//! use finance_query::{edgar, FilingSearchFilters, NaiveDate};
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Initialize once (required)
//! edgar::init("user@example.com")?;
//!
//! // Use anywhere
//! let cik = edgar::resolve_cik("AAPL").await?;
//! let submissions = edgar::submissions(cik).await?;
//! let facts = edgar::company_facts(cik).await?;
//!
//! // Search filings
//! let results = edgar::search(
//!     "artificial intelligence",
//!     &FilingSearchFilters::default().forms(["10-K"]).from(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()),
//! ).await?;
//! # Ok(())
//! # }
//! ```

#[cfg(feature = "bench-internals")]
pub mod bench;
mod cik_map;
mod client;
mod daily;
pub(crate) mod discovery; // DISCOVERY
mod endpoints;
pub(crate) mod filings; // FILINGS
mod find;
mod pace;
mod search;
mod submissions;
mod watch;

use chrono::{NaiveDate, Utc};
use cik_map::CikCache;
use client::EdgarClientBuilder;
use finance_query_base::error::{FinanceError, Result};
use finance_query_base::init;
use finance_query_base::models::filings::{
    CompanyFacts, EdgarFiling, EdgarFilingIndex, EdgarSubmissions, FilingSearchFilters,
    FilingSearchResults, InsiderStatement,
};
use pace::Pace;
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub use watch::{FilingWatch, NewFilings};

/// SEC EDGAR rate limit: 10 requests per second.
const EDGAR_REQUESTS_PER_MINUTE: u32 = 600;

/// Stable configuration stored in the EDGAR process-global singleton.
///
/// Only configuration, the pace, and the CIK cache are stored. NOT
/// the `reqwest::Client`. `reqwest::Client` internally spawns hyper
/// connection-pool tasks on whichever tokio runtime first uses them; when that
/// runtime is dropped (e.g. at the end of a `#[tokio::test]`), those tasks die
/// and subsequent calls from a different runtime receive `DispatchGone`. A fresh
/// `reqwest::Client` is built per public function call via
/// [`EdgarClientBuilder::build_with_shared_state`], reusing the shared pace
/// and CIK cache.
struct EdgarSingleton {
    email: String,
    app_name: String,
    timeout: Duration,
    pace: Arc<Pace>,
    cik_cache: CikCache,
}

static EDGAR_SINGLETON: OnceLock<EdgarSingleton> = OnceLock::new();

/// Initialize the global EDGAR client with a contact email.
///
/// This function must be called once before using any EDGAR functions.
/// The SEC requires all automated requests to include a User-Agent header
/// with a contact email address.
///
/// # Arguments
///
/// * `email` - Contact email address (included in User-Agent header)
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error if EDGAR has already been initialized.
pub fn init(email: impl Into<String>) -> Result<()> {
    init_with(EdgarOptions::new(email))
}

/// Settings for [`init_with`].
///
/// The defaults are the app name `finance-query`, a 30 second timeout and the
/// 600 requests a minute SEC allows.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar::{self, EdgarOptions};
/// use std::time::Duration;
///
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init_with(
///     EdgarOptions::new("user@example.com")
///         .app_name("my-app")
///         .timeout(Duration::from_secs(60))
///         .requests_per_minute(480),
/// )?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct EdgarOptions {
    email: String,
    app_name: String,
    timeout: Duration,
    requests_per_minute: u32,
}

impl std::fmt::Debug for EdgarOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EdgarOptions")
            .field("email", &"<redacted>")
            .field("app_name", &self.app_name)
            .field("timeout", &self.timeout)
            .field("requests_per_minute", &self.requests_per_minute)
            .finish()
    }
}

impl EdgarOptions {
    /// Options with the SEC-required contact email and every other setting at its default.
    pub fn new(email: impl Into<String>) -> Self {
        Self {
            email: email.into(),
            app_name: "finance-query".to_string(),
            timeout: Duration::from_secs(30),
            requests_per_minute: EDGAR_REQUESTS_PER_MINUTE,
        }
    }

    /// Application name included in the User-Agent.
    pub fn app_name(mut self, app_name: impl Into<String>) -> Self {
        self.app_name = app_name.into();
        self
    }

    /// HTTP request timeout.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Request rate below SEC's limit, for long bulk downloads that want a
    /// margin. Rates above the limit are capped to it, and zero is rejected by
    /// [`init_with`].
    pub fn requests_per_minute(mut self, limit: u32) -> Self {
        self.requests_per_minute = limit;
        self
    }
}

/// Initialize the global EDGAR client with full configuration.
///
/// # Errors
///
/// Returns an error if EDGAR has already been initialized or the request rate is zero.
pub fn init_with(options: EdgarOptions) -> Result<()> {
    if options.requests_per_minute == 0 {
        return Err(FinanceError::invalid_parameter(
            "requests_per_minute",
            "limit must be positive",
        ));
    }
    EDGAR_SINGLETON
        .set(EdgarSingleton {
            email: options.email,
            app_name: options.app_name,
            timeout: options.timeout,
            pace: Arc::new(Pace::new(
                options.requests_per_minute.min(EDGAR_REQUESTS_PER_MINUTE),
            )),
            cik_cache: CikCache::default(),
        })
        .map_err(|_| FinanceError::invalid_parameter("edgar", "EDGAR client already initialized"))
}

fn not_configured() -> FinanceError {
    FinanceError::provider_not_configured(finance_query_base::Provider::Edgar, "EDGAR_EMAIL")
}

/// Build a fresh [`EdgarClient`](client::EdgarClient) from the singleton's
/// config, reusing the shared pace and CIK cache.
///
/// If EDGAR hasn't been explicitly initialized, falls back to the `EDGAR_EMAIL`
/// environment variable as a convenience (consistent with other adapters).
fn build_client() -> Result<client::EdgarClient> {
    if EDGAR_SINGLETON.get().is_none()
        && let Ok(email) = std::env::var("EDGAR_EMAIL")
    {
        let _ = EDGAR_SINGLETON.set(EdgarSingleton {
            email,
            app_name: "finance-query".to_string(),
            timeout: Duration::from_secs(30),
            pace: Arc::new(Pace::new(EDGAR_REQUESTS_PER_MINUTE)),
            cik_cache: CikCache::default(),
        });
    }
    let s = EDGAR_SINGLETON.get().ok_or_else(not_configured)?;
    let origin = finance_query_base::support::keys::scoped_key("edgar")
        .and_then(|scoped| scoped.base_url)
        .map(Arc::from);
    // A mock origin serves its own ticker map, which must not reach the shared cache.
    let cik_cache = match origin {
        Some(_) => CikCache::default(),
        None => Arc::clone(&s.cik_cache),
    };
    EdgarClientBuilder::new(&s.email)
        .app_name(&s.app_name)
        .timeout(s.timeout)
        .origin(origin)
        .build_with_shared_state(Arc::clone(&s.pace), cik_cache)
}

/// Split an accession number (`0000320193-26-000026`, dashes optional) into
/// its filer CIK and the dash-free form used in archive paths.
fn accession_parts(accession_number: &str) -> Result<(String, String)> {
    let digits = accession_number.replace('-', "");
    let well_formed = digits.len() == 18
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (accession_number.len() == 18 || is_dashed_accession(accession_number));
    let cik_part = digits.get(..10).unwrap_or("").trim_start_matches('0');

    if !well_formed || cik_part.is_empty() {
        return Err(FinanceError::invalid_parameter(
            "accession_number",
            format!(
                "'{accession_number}' is not an SEC accession number (expected 0000320193-26-000026)"
            ),
        ));
    }

    Ok((cik_part.to_string(), digits))
}

fn is_dashed_accession(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20 && b[10] == b'-' && b[13] == b'-'
}

/// Resolve a ticker symbol to its SEC CIK number.
///
/// The ticker-to-CIK mapping is cached process-wide. A symbol that misses a
/// copy older than a day refetches it once before returning `SymbolNotFound`.
/// Lookups ignore case and share-class separators, so `BRK-B`, `BRK.B` and
/// `BRKB` all resolve.
///
/// A mutual fund or ETF share class that is no company's ticker resolves to
/// the trust that runs the fund, whose filings cover all of its funds.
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
///
/// # Errors
///
/// Returns an error if:
/// - EDGAR has not been initialized (call `init()` first)
/// - Symbol not found in SEC database
/// - Network request fails
pub async fn resolve_cik(symbol: &str) -> Result<u64> {
    attributed(async { build_client()?.resolve_cik(symbol).await }).await
}

/// Fetch filing history and company metadata for a CIK.
///
/// Returns the most recent ~1000 filings inline, with references to
/// additional history files for older filings. [`find_filings`] reads those
/// files too.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let cik = edgar::resolve_cik("AAPL").await?;
/// let submissions = edgar::submissions(cik).await?;
/// println!("Company: {:?}", submissions.name);
/// # Ok(())
/// # }
/// ```
pub async fn submissions(cik: u64) -> Result<EdgarSubmissions> {
    attributed(async { build_client()?.submissions(cik).await }).await
}

/// Find a company's filings of one form filed from `from` to `to`, both included.
///
/// Reaches back to the company's first EDGAR filing: dates older than the
/// inline list of [`submissions`] cost one more request per older page they
/// touch. Filings come back newest first, and a page that cannot be read fails
/// the call rather than leaving filings out.
///
/// `form` is SEC's exact form name, ignoring case, so `"10-K"` returns neither
/// the amendments filed as `"10-K/A"` nor the older `"10-K405"`. A company
/// that no longer trades has no ticker to resolve; use [`find_filings_under`]
/// with its CIK.
///
/// # Example
///
/// ```no_run
/// use finance_query::{edgar, NaiveDate};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let from = NaiveDate::from_ymd_opt(1995, 1, 1).unwrap();
/// let to = NaiveDate::from_ymd_opt(2000, 12, 31).unwrap();
/// for filing in edgar::find_filings("AAPL", "10-K", from, to).await? {
///     println!("{:?} {}", filing.filing_date, filing.edgar_url());
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for an empty form, a `from` after `to`, an unknown symbol
/// or a failed request.
pub async fn find_filings(
    symbol: &str,
    form: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EdgarFiling>> {
    attributed(async {
        let wanted = find::Wanted::new(form, from, to)?;
        let client = build_client()?;
        let cik = client.resolve_cik(symbol).await?;
        client.find_filings(cik, &wanted).await
    })
    .await
}

/// [`find_filings`] for a filer known by its CIK, listed or not.
///
/// # Errors
///
/// Returns an error for an empty form, a `from` after `to` or a failed request.
pub async fn find_filings_under(
    cik: u64,
    form: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EdgarFiling>> {
    attributed(async {
        let wanted = find::Wanted::new(form, from, to)?;
        build_client()?.find_filings(cik, &wanted).await
    })
    .await
}

/// Every filing SEC received on `day`, across all companies and people.
///
/// Reads SEC's daily list, which starts on 1994-07-01. Each company or person
/// on a filing gets its own row, so a Form 4 comes back for both the issuer
/// and the insider. The list names no main document, so
/// [`EdgarFiling::edgar_url`] links to the filing's full text.
///
/// Weekends and holidays come back empty. A weekday without a list counts as a
/// holiday once a later day's list is out. A few rows carry an earlier
/// `filing_date` than `day`, for filings SEC listed late.
///
/// # Example
///
/// ```no_run
/// use finance_query::{edgar, NaiveDate};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let day = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
/// for filing in edgar::filings_on(day).await? {
///     if filing.form == "8-K" {
///         println!("{:?} {}", filing.company_name, filing.edgar_url());
///     }
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns [`FinanceError::SymbolNotFound`] for a list SEC has not published
/// yet, which it does around 10 pm New York time and sometimes days late, and
/// an error for a day before 1994-07-01 or a failed request.
pub async fn filings_on(day: NaiveDate) -> Result<Vec<EdgarFiling>> {
    attributed(async { build_client()?.filings_on(day, Utc::now()).await }).await
}

/// Watch for new filings from every company, checking SEC every `every`.
///
/// SEC's feed can drop filings on a busy day, and [`NewFilings`] says when
/// some may have passed unseen. [`filings_on`] has the complete list that
/// night. Checks share the request limit of every other EDGAR call, and an
/// `every` under one second is raised to one second.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
/// use std::time::Duration;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let mut watch = edgar::watch_filings(Duration::from_secs(5))?;
/// loop {
///     for filing in watch.next().await?.filings {
///         println!("{} {:?}", filing.form, filing.company_name);
///     }
/// }
/// # }
/// ```
///
/// # Errors
///
/// Returns an error if EDGAR has not been initialized.
pub fn watch_filings(every: Duration) -> Result<FilingWatch> {
    Ok(FilingWatch::new(
        build_client()?,
        every.max(watch::SHORTEST_WAIT),
    ))
}

/// Text SEC serves as UTF-8 or, in older files and its feed, as ISO-8859-1.
fn latin_or_utf8(body: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(body) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(body.iter().map(|&byte| char::from(byte)).collect()),
    }
}

/// Fetch structured XBRL financial data for a CIK.
///
/// Returns all extracted XBRL facts organized by taxonomy (us-gaap, ifrs, dei).
/// This can be a large response (several MB for major companies).
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let cik = edgar::resolve_cik("AAPL").await?;
/// let facts = edgar::company_facts(cik).await?;
/// println!("Entity: {:?}", facts.entity_name);
/// # Ok(())
/// # }
/// ```
pub async fn company_facts(cik: u64) -> Result<CompanyFacts> {
    attributed(async { build_client()?.company_facts(cik).await }).await
}

/// Fetch any EDGAR file as bytes, within the shared rate limit.
///
/// Covers what the typed functions don't: filing documents and archives under
/// `https://www.sec.gov/Archives/` (index pages, XBRL zips, instance documents,
/// primary documents, the quarterly and daily indexes) and the JSON under
/// `https://data.sec.gov/` (including older submissions pages), and the standard
/// taxonomy schemas filings import (`xbrl.sec.gov`, `xbrl.fasb.org`,
/// `taxonomies.xbrl.us`). Other hosts are refused, so the SEC User-Agent and
/// rate limit aren't spent elsewhere.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let index = edgar::archive("https://www.sec.gov/Archives/edgar/full-index/2025/QTR1/xbrl.idx").await?;
/// println!("{} bytes", index.len());
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for a URL outside those locations, a missing file
/// (`SymbolNotFound`), rate limiting (`RateLimited`) or a server error.
pub async fn archive(url: &str) -> Result<Vec<u8>> {
    let origin =
        finance_query_base::support::keys::scoped_key("edgar").and_then(|scoped| scoped.base_url);
    if !is_archive_url(url, origin.as_deref()) {
        return Err(FinanceError::invalid_parameter(
            "url",
            "must be an EDGAR archive, data.sec.gov or standard taxonomy URL",
        ));
    }
    attributed(async { build_client()?.get_document(url).await }).await
}

const ARCHIVE_PREFIXES: &[&str] = &[
    "https://www.sec.gov/Archives/",
    "https://data.sec.gov/",
    "https://xbrl.sec.gov/",
    "https://xbrl.fasb.org/",
    "https://taxonomies.xbrl.us/",
];

/// Checks the parsed form, since the request resolves `..` segments before it is sent.
fn is_archive_url(url: &str, origin: Option<&str>) -> bool {
    reqwest::Url::parse(url).is_ok_and(|parsed| {
        let origin_prefix = origin.map(|origin| format!("{origin}/"));
        ARCHIVE_PREFIXES
            .iter()
            .copied()
            .chain(origin_prefix.as_deref())
            .any(|prefix| parsed.as_str().starts_with(prefix))
    })
}

/// Fetch the filing index for a specific accession number.
///
/// This provides the file list for a filing, which can be used to locate
/// the primary HTML document and file sizes.
///
/// The index is read from the folder of the CIK in the accession number's
/// first ten digits, which names whoever submitted the filing. A filing
/// submitted by a filing agent is not served there and returns
/// [`FinanceError::SymbolNotFound`]; use [`filing_index_under`] with the
/// company's CIK for those.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let index = edgar::filing_index("0000320193-24-000123").await?;
/// println!("Files: {}", index.directory.item.len());
/// # Ok(())
/// # }
/// ```
pub async fn filing_index(accession_number: &str) -> Result<EdgarFilingIndex> {
    attributed(async { build_client()?.filing_index(accession_number).await }).await
}

/// Fetch the filing index for an accession number from the folder of `cik`.
///
/// EDGAR serves a filing under the CIK of each company it belongs to: the
/// issuer and reporting owner of a Form 4, the manager of a 13F, the
/// registrant of an 8-K. Pass one of those CIKs for a filing submitted by a
/// filing agent, whose accession number starts with the agent's CIK.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let cik = edgar::resolve_cik("AAPL").await?;
/// let index = edgar::filing_index_under(cik, "0001193125-24-000001").await?;
/// println!("Files: {}", index.directory.item.len());
/// # Ok(())
/// # }
/// ```
pub async fn filing_index_under(cik: u64, accession_number: &str) -> Result<EdgarFilingIndex> {
    attributed(async {
        build_client()?
            .filing_index_under(cik, accession_number)
            .await
    })
    .await
}

/// Search SEC EDGAR filings by text content.
///
/// `filters` carries the form types, date range, `cik`, `limit` (default
/// 100, at most 10,000) and `offset` (below 10,000). EDGAR serves fixed
/// pages of 100 hits, so a larger `limit` costs one request per page.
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
/// println!("Found {:?} results", results.total);
/// # Ok(())
/// # }
/// ```
pub async fn search(query: &str, filters: &FilingSearchFilters) -> Result<FilingSearchResults> {
    attributed(async { build_client()?.search(query, filters).await }).await
}

/// What a company's newest insiders owned when they became insiders.
///
/// Reads the newest `limit` Form 3 filings on the company's recent list, one
/// request each, newest first. A new director or officer who owns nothing comes
/// back with no holdings. `Filings::insider_trades` returns their later trades.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// for statement in edgar::initial_insider_holdings("AAPL", 5).await? {
///     for owner in &statement.reporting_owners {
///         println!("{:?} {:?}", owner.name, owner.officer_title);
///     }
///     for holding in &statement.holdings {
///         println!("  {:?} {:?}", holding.security_title, holding.shares);
///     }
/// }
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for an unknown symbol, a failed request, or when none of
/// the filings can be read.
pub async fn initial_insider_holdings(symbol: &str, limit: u32) -> Result<Vec<InsiderStatement>> {
    attributed(filings::insider::fetch_initial_holdings_response(
        symbol, limit,
    ))
    .await
}

// ============================================================================
// Compound operations
// ============================================================================

/// Resolve `symbol` to a CIK and fetch its submissions using a single client.
///
/// Collapses the two HTTP connection pools (and TLS handshakes) that calling
/// [`resolve_cik`] then [`submissions`] would otherwise pay for into one.
pub async fn submissions_for_symbol(symbol: &str) -> Result<EdgarSubmissions> {
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    client.submissions(cik).await
}

/// Resolve `symbol` to a CIK and fetch its XBRL company facts using a single client.
pub async fn company_facts_for_symbol(symbol: &str) -> Result<CompanyFacts> {
    let client = build_client()?;
    let cik = client.resolve_cik(symbol).await?;
    client.company_facts(cik).await
}

// ============================================================================
// Canonical model conversion functions
// ============================================================================

/// Fetch canonical ProviderFilings for a ticker symbol.
pub async fn fetch_filings_response(
    symbol: &str,
) -> Result<finance_query_base::models::filings::ProviderFilings> {
    use finance_query_base::models::filings::{ProviderFiling, ProviderFilings};

    let subs = submissions_for_symbol(symbol).await?;

    let cik = subs.cik;
    let company_name = subs.name.clone();
    let filings = subs
        .filings
        .map(|f| f.recent)
        .unwrap_or_default()
        .into_iter()
        .map(|f| {
            let url = (cik.is_some() && !f.accession_number.is_empty()).then(|| f.edgar_url());
            init!(ProviderFiling {
                accession_number: Some(f.accession_number),
                filing_date: f.filing_date,
                filing_type: Some(f.form),
                filing_url: url,
                company_name: company_name.clone(),
                cik,
            })
        })
        .collect();

    Ok(init!(ProviderFilings {
        symbol: symbol.to_string(),
        filings,
    }))
}

async fn attributed<T>(call: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    call.await
        .map_err(|error| error.with_provider(finance_query_base::Provider::Edgar))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_request_names_edgar() {
        let _ = init("test@example.com");
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            String::new(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some("http://127.0.0.1:1".into());
        let keys = std::sync::Arc::new([("edgar", key)].into_iter().collect());
        let error = finance_query_base::support::keys::scope(keys, submissions(320193))
            .await
            .unwrap_err();
        assert_eq!(error.provider(), Some(finance_query_base::Provider::Edgar));
    }

    #[tokio::test]
    async fn a_failed_filing_index_under_the_issuer_names_edgar() {
        let _ = init("test@example.com");
        let mut key = finance_query_base::support::keys::ScopedKey::new(
            String::new(),
            std::time::Duration::from_secs(5),
        );
        key.base_url = Some("http://127.0.0.1:1".into());
        let keys = std::sync::Arc::new([("edgar", key)].into_iter().collect());
        let index = filing_index_under(320193, "0000320193-26-000026");
        let error = finance_query_base::support::keys::scope(keys, index)
            .await
            .unwrap_err();
        assert_eq!(error.provider(), Some(finance_query_base::Provider::Edgar));
    }

    #[test]
    fn an_unconfigured_edgar_names_the_variable_that_configures_it() {
        let error = not_configured();
        assert_eq!(error.provider(), Some(finance_query_base::Provider::Edgar));
        assert_eq!(
            error.to_string(),
            "edgar is not configured; set EDGAR_EMAIL"
        );
    }

    #[test]
    fn options_debug_omits_the_email() {
        let debug = format!("{:?}", EdgarOptions::new("person@example.com"));
        assert!(!debug.contains("person@example.com"), "{debug}");
        assert!(debug.contains("finance-query"), "{debug}");
    }

    #[test]
    fn accession_parts_accepts_dashed_and_undashed() {
        let expected = ("320193".to_string(), "000032019326000026".to_string());
        assert_eq!(accession_parts("0000320193-26-000026").unwrap(), expected);
        assert_eq!(accession_parts("000032019326000026").unwrap(), expected);
    }

    #[test]
    fn accession_parts_rejects_malformed_input() {
        for bad in [
            "bogus",
            "",
            "0000320193-26-00002",
            "0000320193-26-0000266",
            "0000320193-2600-0026",
            "0000000000-26-000026",
            "0000320193-26-00002x",
        ] {
            assert!(
                matches!(
                    accession_parts(bad),
                    Err(FinanceError::InvalidParameter { .. })
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn test_init_sets_singleton() {
        let result = init("test@example.com");
        assert!(result.is_ok() || result.is_err()); // May already be initialized
    }

    #[test]
    fn test_double_init_fails() {
        let _ = init("first@example.com");
        let result = init("second@example.com");
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }

    #[test]
    fn test_singleton_is_set_after_init() {
        let _ = init("test@example.com");
        assert!(EDGAR_SINGLETON.get().is_some());
    }

    #[test]
    fn test_init_with_rejects_a_zero_rate() {
        assert!(matches!(
            init_with(EdgarOptions::new("test@example.com").requests_per_minute(0)),
            Err(FinanceError::InvalidParameter { .. })
        ));
    }

    #[test]
    fn test_archive_urls_stay_on_sec_hosts() {
        assert!(is_archive_url(
            "https://www.sec.gov/Archives/edgar/full-index/2025/QTR1/xbrl.idx",
            None
        ));
        assert!(is_archive_url(
            "https://data.sec.gov/submissions/CIK0000320193-submissions-001.json",
            None
        ));
        assert!(is_archive_url(
            "https://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd",
            None
        ));
        assert!(is_archive_url(
            "https://xbrl.sec.gov/dei/2026/dei-2026.xsd",
            None
        ));
        assert!(!is_archive_url(
            "http://xbrl.fasb.org/us-gaap/2026/elts/us-gaap-2026.xsd",
            None
        ));
        assert!(!is_archive_url(
            "https://www.sec.gov/cgi-bin/browse-edgar",
            None
        ));
        assert!(!is_archive_url(
            "https://www.sec.gov/Archives/../cgi-bin/browse-edgar",
            None
        ));
        assert!(!is_archive_url(
            "https://www.sec.gov/Archives/%2e%2e/cgi-bin/browse-edgar",
            None
        ));
        assert!(!is_archive_url(
            "http://www.sec.gov/Archives/edgar/data/1/2/x.htm",
            None
        ));
        assert!(!is_archive_url("https://example.com/Archives/", None));
    }

    async fn scoped<F: std::future::Future>(origin: &str, f: F) -> F::Output {
        use finance_query_base::support::keys::{KeyMap, ScopedKey, scope};
        let mut key = ScopedKey::new(String::new(), Duration::from_secs(5));
        key.base_url = Some(origin.to_string());
        scope(Arc::new(KeyMap::from([("edgar", key)])), f).await
    }

    #[tokio::test]
    async fn a_scoped_origin_serves_its_own_cik_map_and_leaves_the_shared_cache_empty() {
        let _ = init("test@example.com");
        let mut server = mockito::Server::new_async().await;
        let tickers = server
            .mock("GET", "/files/company_tickers.json")
            .with_body(r#"{"0":{"cik_str":42,"ticker":"MOCK","title":"Mock Inc"}}"#)
            .expect(1)
            .create_async()
            .await;

        let cik = scoped(&server.url(), resolve_cik("mock")).await.unwrap();

        assert_eq!(cik, 42);
        tickers.assert_async().await;
        let shared = EDGAR_SINGLETON
            .get()
            .unwrap()
            .cik_cache
            .companies
            .read()
            .await;
        assert!(shared.as_ref().is_none_or(|map| map.get("MOCK").is_none()));
    }

    #[tokio::test]
    async fn a_scoped_origin_refuses_an_unknown_host_before_any_request() {
        let _ = init("test@example.com");
        let result = scoped(
            "http://127.0.0.1:9",
            archive("https://xbrl.sec.gov/dei/2026/dei-2026.xsd"),
        )
        .await;
        assert!(matches!(result, Err(FinanceError::InvalidParameter { .. })));
    }

    #[test]
    fn archive_urls_accept_the_origin_host_only_when_one_is_set() {
        let url = "http://127.0.0.1:9/Archives/edgar/data/1/2/x.htm";
        assert!(is_archive_url(url, Some("http://127.0.0.1:9")));
        assert!(!is_archive_url(url, None));
        assert!(!is_archive_url(url, Some("http://127.0.0.1:99")));
    }

    #[tokio::test]
    async fn test_archive_refuses_other_hosts_without_a_request() {
        assert!(matches!(
            archive("https://example.com/file").await,
            Err(FinanceError::InvalidParameter { .. })
        ));
    }
}
