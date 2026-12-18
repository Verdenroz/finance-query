//! Senate eFD headless-Chromium browser client.
//!
//! `efdsearch.senate.gov` has no query API. Search results and each
//! filing's transaction table render client-side, behind Akamai bot
//! protection. A vanilla headless Chromium needs specific launch flags to
//! pass it. The block is also IP-reputation-based: the same flags pass from
//! a residential IP and fail (403, `errors.edgesuite.net`) from a VPN or
//! cloud/VPS IP. Repeated requests in a short window can also trigger a
//! separate, IP-independent rate block. This adapter can't bypass either
//! kind of block, but it does recognize Akamai's "Access Denied" error page
//! and fail immediately instead of polling out the full element-detection
//! timeout.
//!
//! The disclaimer checkbox on `/search/home/` isn't always shown: some
//! sessions land straight on the search page, so the search flow treats it
//! as optional rather than erroring when it's absent.
//!
//! A blocked or rate-limited caller still sees every fetch fail, which
//! [`crate::providers::congresstrades`] treats as zero rows from this
//! source, not a hard failure.

use std::time::Duration;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chromiumoxide::element::Element;
use chromiumoxide::page::Page;
use futures::StreamExt;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;

pub(super) const SENATE_BASE: &str = "https://efdsearch.senate.gov";

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/151.0.0.0 Safari/537.36";

const ELEMENT_POLL_INTERVAL: Duration = Duration::from_millis(200);
const ELEMENT_POLL_ATTEMPTS: usize = 75;

/// Akamai's block page renders in 1-2s, same as the real page, so checking
/// past this window would just add latency without catching anything the
/// earlier attempts didn't.
const BLOCK_CHECK_ATTEMPTS: usize = 5;
const AKAMAI_BLOCK_MARKERS: [&str; 2] = ["edgesuite.net", "Access Denied"];

async fn akamai_block_reason(page: &Page) -> Option<&'static str> {
    let content = page.content().await.ok()?;
    AKAMAI_BLOCK_MARKERS
        .iter()
        .any(|marker| content.contains(marker))
        .then_some("blocked by Akamai (IP reputation or rate limit)")
}

/// Set to `1` to launch Chromium without its sandbox, for hosts where the
/// sandbox cannot start (a container with no user namespaces and
/// no-new-privileges). This lowers the isolation between the browser and the
/// host, so leave it unset wherever the sandbox works.
const NO_SANDBOX_ENV: &str = "FINANCE_QUERY_CHROMIUM_NO_SANDBOX";

fn no_sandbox_requested(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Chromium cannot start its sandbox as root, so root launches without it.
fn runs_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| effective_uid(&status))
        == Some(0)
}

/// The effective uid: the second field of the `Uid:` line in `/proc/<pid>/status`.
fn effective_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn browser_error(e: impl std::fmt::Display) -> FinanceError {
    FinanceError::provider_error(Provider::CongressTrades, format!("Senate eFD: {e}"))
}

pub(super) struct SenateTradesClient {
    browser: Browser,
    handler: tokio::task::JoinHandle<()>,
}

impl SenateTradesClient {
    /// Launch a fresh headless Chromium instance for one fetch. Not pooled:
    /// each call to `fetch_congressional_trades_response` gets its own
    /// browser/session, closed at the end of that call.
    pub(super) async fn launch() -> Result<Self> {
        let builder = BrowserConfig::builder();
        let builder = if runs_as_root()
            || no_sandbox_requested(std::env::var(NO_SANDBOX_ENV).ok().as_deref())
        {
            builder.no_sandbox()
        } else {
            builder
        };
        let config = builder
            .arg("--disable-blink-features=AutomationControlled")
            .arg("--headless=new")
            .arg(format!("--user-agent={USER_AGENT}"))
            .build()
            .map_err(browser_error)?;
        let (browser, mut handler) = Browser::launch(config).await.map_err(browser_error)?;
        let handler = tokio::spawn(async move {
            while let Some(event) = handler.next().await {
                if event.is_err() {
                    break;
                }
            }
        });
        Ok(Self { browser, handler })
    }

    pub(super) async fn new_page(&self, url: &str) -> Result<Page> {
        self.browser
            .new_page(CreateTargetParams::new(url))
            .await
            .map_err(browser_error)
    }

    /// Close the browser and wait for its event-forwarding task to exit.
    pub(super) async fn close(mut self) {
        self.browser.close().await.ok();
        self.browser.wait().await.ok();
        let _ = (&mut self.handler).await;
    }
}

/// Poll briefly for an element that may legitimately not exist, e.g. the
/// disclaimer checkbox when the site skips straight to the search page for
/// this session. Returns `None` rather than erroring if it never appears.
pub(super) async fn find_element_if_present(page: &Page, selector: &str) -> Option<Element> {
    for _ in 0..BLOCK_CHECK_ATTEMPTS {
        if let Ok(element) = page.find_element(selector).await {
            return Some(element);
        }
        tokio::time::sleep(ELEMENT_POLL_INTERVAL).await;
    }
    None
}

/// Poll for one element until it exists, since the results and report tables
/// render asynchronously after the page load completes.
pub(super) async fn wait_for_element(page: &Page, selector: &str) -> Result<Element> {
    for attempt in 0..ELEMENT_POLL_ATTEMPTS {
        if let Ok(element) = page.find_element(selector).await {
            return Ok(element);
        }
        if attempt < BLOCK_CHECK_ATTEMPTS
            && let Some(reason) = akamai_block_reason(page).await
        {
            return Err(browser_error(reason));
        }
        tokio::time::sleep(ELEMENT_POLL_INTERVAL).await;
    }
    Err(browser_error(format!("timed out waiting for {selector}")))
}

/// Poll for at least one matching element, for tables whose rows arrive via
/// an AJAX call after the initial (empty) render.
pub(super) async fn wait_for_elements(page: &Page, selector: &str) -> Result<Vec<Element>> {
    for attempt in 0..ELEMENT_POLL_ATTEMPTS {
        if let Ok(elements) = page.find_elements(selector).await
            && !elements.is_empty()
        {
            return Ok(elements);
        }
        if attempt < BLOCK_CHECK_ATTEMPTS
            && let Some(reason) = akamai_block_reason(page).await
        {
            return Err(browser_error(reason));
        }
        tokio::time::sleep(ELEMENT_POLL_INTERVAL).await;
    }
    Err(browser_error(format!("timed out waiting for {selector}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_1_requests_no_sandbox() {
        assert!(no_sandbox_requested(Some("1")));
        assert!(!no_sandbox_requested(Some("0")));
        assert!(!no_sandbox_requested(Some("true")));
        assert!(!no_sandbox_requested(None));
    }

    #[test]
    fn effective_uid_is_the_second_uid_field() {
        let status =
            "Name:\tchrome\nUmask:\t0022\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(effective_uid(status), Some(0));
        assert_eq!(effective_uid("Uid:\t1000\t1000\t1000\t1000\n"), Some(1000));
        assert_eq!(effective_uid("Name:\tchrome\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn root_detection_matches_the_owner_of_a_new_file() {
        use std::os::unix::fs::MetadataExt;
        let path = std::env::temp_dir().join(format!("fq-root-check-{}", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        let owner = std::fs::metadata(&path).unwrap().uid();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(runs_as_root(), owner == 0);
    }
}
