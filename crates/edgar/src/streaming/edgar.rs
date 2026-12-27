//! New SEC filings, polled from EDGAR's feed of the latest ones.
//!
//! SEC pushes nothing, so a background task reads the feed on an interval and
//! broadcasts the filings it has not seen before.

use std::collections::{HashSet, VecDeque};
use std::num::NonZeroU64;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use futures::stream::Stream;
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

use crate::adapters::edgar::build_client;
use crate::adapters::edgar::client::EdgarClient;
use crate::adapters::edgar::filings::latest::{FeedEntry, PAGE, fetch_latest_filings};
use finance_query_base::error::{FinanceError, Result, StreamErrorKind};
use finance_query_base::models::filings::EdgarFiling;
use finance_query_base::support::streaming::handle::SourceStream;
use finance_query_base::support::streaming::source::StreamCommand;

/// Default interval between reads of the feed.
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Channel capacity, above the most filings one poll can return.
const CHANNEL_CAPACITY: usize = 4096;

/// Pages read back in one poll to reach filings already seen.
const MAX_PAGES: usize = 10;

/// Cap on remembered feed entries, several times a busy day's count.
const SEEN_CAP: usize = 50_000;

/// What the poll loop broadcasts.
#[derive(Clone)]
enum FeedUpdate {
    Filing(EdgarFiling),
    /// Filings may have passed unseen, for the reason given.
    Gap(String),
}

/// A continuous subscription to new SEC filings from every company.
///
/// Polls EDGAR's feed on an interval (5 seconds by default, configurable via
/// [`FilingStreamBuilder::poll_interval`]) and yields each [`EdgarFiling`] as
/// it is first seen: the 100 newest entries on subscribe, then only new ones,
/// oldest first. A filing comes back once for each company or person on it, so
/// a Form 4 yields both the issuer and the insider. Requires `edgar::init` or
/// `EDGAR_EMAIL`, and shares the request limit of every other EDGAR call.
///
/// When more filings arrive between two polls than can be read back, or an
/// entry cannot be read, the stream yields a [`FinanceError::Stream`] of kind
/// `Lagged` in their place and carries on. SEC's feed can also leave filings
/// out on a busy day, and `edgar::filings_on` has the complete list that night.
///
/// A failed poll is logged and retried on the next interval, unless SEC
/// rejected the client ([`FinanceError::AuthenticationFailed`]): the stream
/// yields that error and ends.
///
/// # Example
///
/// ```no_run
/// use finance_query::edgar;
/// use finance_query::streaming::FilingStream;
/// use futures::StreamExt;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// edgar::init("user@example.com")?;
/// let mut stream = FilingStream::subscribe().await?;
///
/// while let Some(filing) = stream.next().await {
///     let filing = filing?;
///     println!("{} {:?}", filing.form, filing.company_name);
/// }
/// # Ok(())
/// # }
/// ```
pub struct FilingStream {
    inner: SourceStream<FeedUpdate>,
}

impl FilingStream {
    /// Subscribe to new filings, polling every 5 seconds. Use
    /// [`FilingStreamBuilder`] to customize the poll interval.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::ProviderNotConfigured`] if EDGAR has no contact
    /// email.
    pub async fn subscribe() -> Result<Self> {
        FilingStreamBuilder::new().build().await
    }

    fn start(client: EdgarClient, poll_interval: Duration) -> Self {
        Self {
            inner: SourceStream::spawn(CHANNEL_CAPACITY, move |broadcast_tx, command_rx| {
                run_filing_loop(client, poll_interval, broadcast_tx, command_rx)
            }),
        }
    }

    /// Create an independent receiver sharing this subscription's background
    /// task.
    pub fn resubscribe(&self) -> Self {
        Self {
            inner: self.inner.resubscribe(),
        }
    }

    /// Stop polling and close the stream.
    pub async fn close(&self) {
        self.inner.close().await;
    }
}

impl Stream for FilingStream {
    type Item = Result<EdgarFiling>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx).map(|update| {
            update.map(|update| match update? {
                FeedUpdate::Filing(filing) => Ok(filing),
                FeedUpdate::Gap(reason) => {
                    Err(FinanceError::stream(StreamErrorKind::Lagged, reason))
                }
            })
        })
    }
}

/// Builder for a [`FilingStream`] with a custom poll interval.
pub struct FilingStreamBuilder {
    poll_interval: Duration,
}

impl FilingStreamBuilder {
    /// Create a builder with the default 5-second interval.
    pub fn new() -> Self {
        Self {
            poll_interval: DEFAULT_POLL_INTERVAL,
        }
    }

    /// Set the interval between polls (default: 5 seconds).
    ///
    /// The interval must be greater than zero; [`build`](Self::build) rejects zero.
    pub fn poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    /// Start the stream.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] if the poll interval is zero,
    /// and [`FinanceError::ProviderNotConfigured`] if EDGAR has no contact
    /// email.
    pub async fn build(self) -> Result<FilingStream> {
        if self.poll_interval.is_zero() {
            return Err(FinanceError::invalid_parameter(
                "poll_interval",
                "must be greater than zero",
            ));
        }
        Ok(FilingStream::start(build_client()?, self.poll_interval))
    }
}

impl Default for FilingStreamBuilder {
    fn default() -> Self {
        Self::new()
    }
}

async fn run_filing_loop(
    client: EdgarClient,
    poll_interval: Duration,
    broadcast_tx: broadcast::Sender<FeedUpdate>,
    mut command_rx: mpsc::Receiver<StreamCommand>,
) -> Result<()> {
    let mut seen = Seen::default();
    let mut ticker = tokio::time::interval(poll_interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                match poll_feed(&client, &mut seen).await {
                    Ok(updates) => {
                        for update in updates {
                            let _ = broadcast_tx.send(update);
                        }
                    }
                    Err(e) if ends_stream(&e) => return Err(e),
                    Err(e) => warn!(target: log_target!(), "filing stream poll failed: {e}"),
                }
            }
            cmd = command_rx.recv() => {
                if matches!(cmd, Some(StreamCommand::Close) | None) {
                    return Ok(());
                }
            }
        }
    }
}

/// A poll failure that the next poll would repeat.
fn ends_stream(e: &FinanceError) -> bool {
    matches!(e, FinanceError::AuthenticationFailed { .. })
}

/// Read back to the entries already seen and return the new ones, oldest first.
///
/// Nothing is remembered until every page is read, so a failed poll loses no
/// filing.
async fn poll_feed(client: &EdgarClient, seen: &mut Seen) -> Result<Vec<FeedUpdate>> {
    let first_poll = seen.keys.is_empty();
    let mut taken = HashSet::new();
    let mut new: Vec<FeedEntry> = Vec::new();
    let mut overrun = false;
    for page in 0..MAX_PAGES {
        let entries = fetch_latest_filings(client, page).await?;
        let full = entries.len() >= PAGE;
        let mut reached_seen = false;
        for entry in entries {
            let key = key(&entry);
            if seen.keys.contains(&key) {
                reached_seen = true;
            } else if taken.insert(key) {
                new.push(entry);
            }
        }
        if first_poll || reached_seen || !full {
            break;
        }
        overrun = page + 1 == MAX_PAGES;
    }

    let mut updates = Vec::with_capacity(new.len() + 1);
    if overrun {
        updates.push(FeedUpdate::Gap(
            "more filings arrived than one poll can read back".to_string(),
        ));
    }
    for entry in new.into_iter().rev() {
        seen.insert(key(&entry));
        updates.push(match entry {
            Ok(filing) => FeedUpdate::Filing(filing),
            Err(id) => FeedUpdate::Gap(format!("unreadable feed entry {id}")),
        });
    }
    Ok(updates)
}

type Key = (String, Option<NonZeroU64>);

fn key(entry: &FeedEntry) -> Key {
    match entry {
        Ok(filing) => (filing.accession_number.clone(), filing.cik),
        Err(id) => (id.clone(), None),
    }
}

/// Entries already broadcast, forgetting the oldest beyond [`SEEN_CAP`].
#[derive(Default)]
struct Seen {
    order: VecDeque<Key>,
    keys: HashSet<Key>,
}

impl Seen {
    fn insert(&mut self, key: Key) {
        if self.keys.insert(key.clone()) {
            self.order.push_back(key);
        }
        while self.order.len() > SEEN_CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.keys.remove(&oldest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::support::keys::{KeyMap, ScopedKey, scope};
    use futures::StreamExt;
    use mockito::{Matcher, Mock, Server, ServerGuard};
    use std::sync::Arc;

    fn entry(number: usize, title: &str) -> String {
        format!(
            "<entry><title>{title}</title>\
             <id>urn:tag:sec.gov,2008:accession-number=0001193125-26-{number:06}</id></entry>"
        )
    }

    fn feed(entries: impl IntoIterator<Item = String>) -> String {
        format!(
            "<feed>{}</feed>",
            entries.into_iter().collect::<Vec<_>>().concat()
        )
    }

    /// Filings `newest` down to `oldest`, as the feed lists them.
    fn page(newest: usize, oldest: usize) -> String {
        feed(
            (oldest..=newest)
                .rev()
                .map(|n| entry(n, "8-K - Acme Corp (0000320193) (Filer)")),
        )
    }

    async fn serve(server: &mut ServerGuard, page: usize, status: usize, body: &str) -> Mock {
        server
            .mock("GET", "/cgi-bin/browse-edgar")
            .match_query(Matcher::UrlEncoded(
                "start".into(),
                (page * PAGE).to_string(),
            ))
            .with_status(status)
            .with_body(body)
            .create_async()
            .await
    }

    async fn stream(server: &ServerGuard) -> FilingStream {
        let _ = crate::adapters::edgar::init("test@example.com");
        let mut key = ScopedKey::new(String::new(), Duration::from_secs(5));
        key.base_url = Some(server.url());
        let builder = FilingStreamBuilder::new().poll_interval(Duration::from_millis(20));
        scope(Arc::new(KeyMap::from([("edgar", key)])), async move {
            builder.build().await
        })
        .await
        .unwrap()
    }

    async fn next(stream: &mut FilingStream) -> Result<EdgarFiling> {
        tokio::time::timeout(Duration::from_secs(10), stream.next())
            .await
            .expect("no update")
            .expect("stream ended")
    }

    fn number(filing: &EdgarFiling) -> usize {
        filing.accession_number[14..].parse().unwrap()
    }

    async fn numbers(stream: &mut FilingStream, count: usize) -> Vec<usize> {
        let mut numbers = Vec::new();
        for _ in 0..count {
            numbers.push(number(&next(stream).await.unwrap()));
        }
        numbers
    }

    async fn stays_quiet(stream: &mut FilingStream) -> bool {
        tokio::time::timeout(Duration::from_millis(400), stream.next())
            .await
            .is_err()
    }

    #[tokio::test]
    async fn only_filings_not_seen_before_come_back_oldest_first() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, 200, &page(3, 1)).await;
        let mut stream = stream(&server).await;
        assert_eq!(numbers(&mut stream, 3).await, [1, 2, 3]);

        first.remove_async().await;
        serve(&mut server, 0, 200, &page(5, 2)).await;

        assert_eq!(numbers(&mut stream, 2).await, [4, 5]);
        assert!(stays_quiet(&mut stream).await);
    }

    #[tokio::test]
    async fn one_filing_comes_back_for_each_company_on_it() {
        let mut server = Server::new_async().await;
        let body = feed([
            entry(1, "4 - Acme Corp (0000320193) (Issuer)"),
            entry(1, "4 - DOE JANE (0000000042) (Reporting)"),
        ]);
        serve(&mut server, 0, 200, &body).await;
        assert_eq!(numbers(&mut stream(&server).await, 2).await, [1, 1]);
    }

    #[tokio::test]
    async fn a_rush_is_read_back_to_the_last_filing_seen() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, 200, &page(10, 1)).await;
        let mut stream = stream(&server).await;
        numbers(&mut stream, 10).await;

        serve(&mut server, 1, 200, &page(60, 1)).await;
        first.remove_async().await;
        serve(&mut server, 0, 200, &page(160, 61)).await;

        assert_eq!(
            numbers(&mut stream, 150).await,
            (11..=160).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn a_rush_too_big_to_read_back_yields_a_lag_and_carries_on() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, 200, &page(1, 1)).await;
        let mut stream = stream(&server).await;
        numbers(&mut stream, 1).await;

        for n in (1..MAX_PAGES).rev() {
            let newest = 5_000 - n * PAGE;
            serve(&mut server, n, 200, &page(newest, newest - PAGE + 1)).await;
        }
        first.remove_async().await;
        serve(&mut server, 0, 200, &page(5_000, 4_901)).await;

        assert!(matches!(
            next(&mut stream).await,
            Err(FinanceError::Stream {
                kind: StreamErrorKind::Lagged,
                ..
            })
        ));
        assert_eq!(
            numbers(&mut stream, MAX_PAGES * PAGE).await,
            (4_001..=5_000).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn an_unreadable_entry_is_reported_once() {
        let mut server = Server::new_async().await;
        let body = feed([
            entry(2, "8-K - Acme Corp (0000320193) (Filer)"),
            entry(1, "8-K - No Number (Filer)"),
        ]);
        serve(&mut server, 0, 200, &body).await;
        let mut stream = stream(&server).await;

        let gap = next(&mut stream).await.unwrap_err().to_string();
        assert!(gap.contains("0001193125-26-000001"), "{gap}");
        assert_eq!(numbers(&mut stream, 1).await, [2]);
        assert!(stays_quiet(&mut stream).await);
    }

    #[tokio::test]
    async fn a_failed_poll_is_retried_and_loses_nothing() {
        let mut server = Server::new_async().await;
        let first = serve(&mut server, 0, 200, &page(100, 1)).await;
        let mut stream = stream(&server).await;
        numbers(&mut stream, 100).await;

        let failing = serve(&mut server, 1, 503, "").await;
        first.remove_async().await;
        serve(&mut server, 0, 200, &page(250, 151)).await;
        assert!(stays_quiet(&mut stream).await);

        failing.remove_async().await;
        serve(&mut server, 1, 200, &page(150, 51)).await;
        assert_eq!(
            numbers(&mut stream, 150).await,
            (101..=250).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn a_rejected_client_ends_the_stream() {
        let mut server = Server::new_async().await;
        serve(&mut server, 0, 403, "").await;
        let mut stream = stream(&server).await;

        assert!(matches!(
            next(&mut stream).await,
            Err(FinanceError::AuthenticationFailed { .. })
        ));
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn close_ends_the_stream() {
        let mut server = Server::new_async().await;
        serve(&mut server, 0, 200, &feed([])).await;
        let mut stream = stream(&server).await;
        stream.close().await;
        let ended = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
        assert!(matches!(ended, Ok(None)));
    }

    #[tokio::test]
    async fn a_zero_poll_interval_is_rejected() {
        let result = FilingStreamBuilder::new()
            .poll_interval(Duration::ZERO)
            .build()
            .await;
        assert!(matches!(
            result,
            Err(FinanceError::InvalidParameter { ref param, .. }) if param == "poll_interval"
        ));
    }

    #[test]
    fn the_oldest_entries_are_forgotten_first() {
        let mut seen = Seen::default();
        for n in 0..=SEEN_CAP {
            seen.insert((n.to_string(), None));
        }
        assert_eq!(seen.keys.len(), SEEN_CAP);
        assert!(!seen.keys.contains(&("0".to_string(), None)));
        assert!(seen.keys.contains(&("1".to_string(), None)));
    }
}
