//! Continuous RSS/Atom polling exposed as a `Stream`, for a source that's
//! inherently pull-only (RSS/Atom has no server push): a background task
//! polls the configured sources on an interval and broadcasts newly-seen
//! entries (deduplicated by URL) to every subscriber.

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use futures::stream::Stream;
use tokio::sync::{broadcast, mpsc};

use super::subscription::Subscription;
use crate::error::{FinanceError, Result, StreamErrorKind};
use crate::feeds::{FeedEntry, FeedSource, dedup_key, fetch_answering};

/// Default interval between polls of all subscribed sources.
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(300);

/// Channel capacity for news entries (much lower churn than price ticks).
const CHANNEL_CAPACITY: usize = 256;

/// Cap on remembered entry URLs used for new-vs-seen dedup, bounding memory
/// for long-running subscriptions.
const SEEN_CAP: usize = 2000;

enum FeedCommand {
    AddSources(Vec<FeedSource>),
    RemoveSources(Vec<String>),
    Close,
}

/// A continuous subscription to one or more RSS/Atom sources.
///
/// Polls the configured sources on an interval (5 minutes by default,
/// configurable via [`NewsStreamBuilder::poll_interval`]) and yields entries
/// as they're first seen: an initial batch on subscribe, then only new items
/// on each subsequent poll. Backed by a broadcast channel, so
/// [`resubscribe`](Self::resubscribe) supports multiple independent
/// consumers of the same subscription.
///
/// A source that fails to load is skipped for that poll and tried again on
/// the next one. When no HTTP client can be built for polling, the stream
/// yields a [`FinanceError::Stream`] of kind `Connect` and ends.
///
/// # Example
///
/// ```no_run
/// # use finance_query_base as finance_query;
/// use finance_query::streaming::NewsStream;
/// use finance_query::feeds::FeedSource;
/// use futures::StreamExt;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let mut stream =
///     NewsStream::subscribe([FeedSource::Bloomberg, FeedSource::MarketWatch]).await?;
///
/// while let Some(entry) = stream.next().await {
///     let entry = entry?;
///     println!("[{}] {}", entry.source, entry.title);
/// }
/// # Ok(())
/// # }
/// ```
pub struct NewsStream {
    inner: Subscription<FeedEntry, FeedCommand>,
}

impl NewsStream {
    /// Subscribe to a continuous stream of new entries from the given
    /// sources, polling every 5 minutes. Use [`NewsStreamBuilder`] to
    /// customize the poll interval.
    pub async fn subscribe(sources: impl IntoIterator<Item = FeedSource>) -> Result<Self> {
        NewsStreamBuilder::new().sources(sources).build().await
    }

    fn start(sources: Vec<FeedSource>, poll_interval: Duration, per_source: bool) -> Self {
        let inner = Subscription::start(CHANNEL_CAPACITY, 32, move |broadcast_tx, command_rx| {
            run_feed_loop(
                sources,
                poll_interval,
                per_source,
                move |sources| fetch_answering(sources, per_source),
                broadcast_tx,
                command_rx,
                CHANNEL_CAPACITY,
            )
        });
        NewsStream { inner }
    }

    /// Create a new receiver for this stream.
    ///
    /// Useful when you need multiple consumers of the same news subscription.
    pub fn resubscribe(&self) -> Self {
        NewsStream {
            inner: self.inner.resubscribe(),
        }
    }

    /// Add more sources to the subscription.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use finance_query_base as finance_query;
    /// use finance_query::streaming::NewsStream;
    /// use finance_query::feeds::FeedSource;
    ///
    /// # async fn example() -> finance_query::Result<()> {
    /// let stream = NewsStream::subscribe([FeedSource::Bloomberg]).await?;
    /// stream.add_sources([FeedSource::MarketWatch, FeedSource::WsjMarkets]).await;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn add_sources(&self, sources: impl IntoIterator<Item = FeedSource>) {
        self.inner
            .send(FeedCommand::AddSources(sources.into_iter().collect()))
            .await;
    }

    /// Remove sources from the subscription (matched by [`FeedSource::url`]).
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use finance_query_base as finance_query;
    /// use finance_query::streaming::NewsStream;
    /// use finance_query::feeds::FeedSource;
    ///
    /// # async fn example() -> finance_query::Result<()> {
    /// let stream = NewsStream::subscribe([FeedSource::Bloomberg, FeedSource::MarketWatch]).await?;
    /// stream.remove_sources([FeedSource::MarketWatch]).await;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn remove_sources(&self, sources: impl IntoIterator<Item = FeedSource>) {
        let urls = sources.into_iter().map(|s| s.url()).collect();
        self.inner.send(FeedCommand::RemoveSources(urls)).await;
    }

    /// Stop polling and close the stream.
    pub async fn close(&self) {
        self.inner.send(FeedCommand::Close).await;
    }
}

impl Stream for NewsStream {
    type Item = Result<FeedEntry>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

/// Builder for creating a [`NewsStream`] with custom configuration.
pub struct NewsStreamBuilder {
    sources: Vec<FeedSource>,
    poll_interval: Duration,
    per_source: bool,
}

impl NewsStreamBuilder {
    /// Create a new builder with no sources and the default 5-minute poll interval.
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
            poll_interval: DEFAULT_POLL_INTERVAL,
            per_source: false,
        }
    }

    /// Add sources to subscribe to.
    pub fn sources(mut self, sources: impl IntoIterator<Item = FeedSource>) -> Self {
        self.sources.extend(sources);
        self
    }

    /// Set the interval between polls of all subscribed sources (default: 5 minutes).
    ///
    /// The interval must be greater than zero; [`build`](Self::build) rejects zero.
    pub fn poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    /// Deduplicate by source and URL, so an article two sources list is
    /// yielded once for each. For servers that fan one stream out to clients
    /// holding different sources.
    #[doc(hidden)]
    pub fn dedup_per_source(mut self) -> Self {
        self.per_source = true;
        self
    }

    /// Start the news stream.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::InvalidParameter`] if the poll interval is zero.
    pub async fn build(self) -> Result<NewsStream> {
        if self.poll_interval.is_zero() {
            return Err(FinanceError::invalid_parameter(
                "poll_interval",
                "must be greater than zero",
            ));
        }
        Ok(NewsStream::start(
            self.sources,
            self.poll_interval,
            self.per_source,
        ))
    }
}

impl Default for NewsStreamBuilder {
    fn default() -> Self {
        Self::new()
    }
}

async fn run_feed_loop<F, Fut>(
    initial_sources: Vec<FeedSource>,
    poll_interval: Duration,
    per_source: bool,
    fetch: F,
    broadcast_tx: broadcast::Sender<FeedEntry>,
    mut command_rx: mpsc::Receiver<FeedCommand>,
    capacity: usize,
) -> Result<()>
where
    F: Fn(Vec<FeedSource>) -> Fut,
    Fut: Future<Output = Result<Vec<FeedEntry>>>,
{
    let mut sources: Vec<(String, FeedSource)> =
        initial_sources.into_iter().map(|s| (s.url(), s)).collect();
    // Dedup key -> the last poll that returned it.
    let mut seen: HashMap<(Option<String>, String), u64> = HashMap::new();
    let mut poll: u64 = 0;

    let mut ticker = tokio::time::interval(poll_interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if sources.is_empty() {
                    continue;
                }
                let batch = sources.iter().map(|(_, s)| s.clone()).collect();
                match fetch(batch).await {
                    Ok(entries) => {
                        poll += 1;
                        // A poll sends no more than the channel holds, so the overflow waits
                        // unseen for the next poll instead of displacing the newest entries.
                        let mut sent = 0;
                        for entry in entries {
                            let key = dedup_key(&entry, per_source);
                            if let Some(last) = seen.get_mut(&key) {
                                *last = poll;
                            } else if sent < capacity {
                                sent += 1;
                                seen.insert(key, poll);
                                let _ = broadcast_tx.send(entry);
                            }
                        }
                        forget_least_recent(&mut seen, poll);
                    }
                    Err(e) => {
                        return Err(FinanceError::stream(StreamErrorKind::Connect, format!("news poll failed: {e}")));
                    }
                }
            }
            cmd = command_rx.recv() => {
                match cmd {
                    Some(FeedCommand::AddSources(new_sources)) => {
                        for s in new_sources {
                            let url = s.url();
                            if let Some(existing) = sources.iter_mut().find(|(u, _)| *u == url) {
                                existing.1 = s;
                            } else {
                                sources.push((url, s));
                            }
                        }
                    }
                    Some(FeedCommand::RemoveSources(urls)) => {
                        sources.retain(|(u, _)| !urls.contains(u));
                    }
                    Some(FeedCommand::Close) | None => return Ok(()),
                }
            }
        }
    }
}

/// Shrink `seen` back to [`SEEN_CAP`] by forgetting the keys whose last
/// sighting is oldest. Keys the current poll returned are never forgotten, so
/// a poll larger than the cap can't re-emit its own entries on the next poll.
fn forget_least_recent<K: Eq + Hash>(seen: &mut HashMap<K, u64>, poll: u64) {
    let excess = seen.len().saturating_sub(SEEN_CAP);
    if excess == 0 {
        return;
    }
    let mut older: Vec<u64> = seen.values().copied().filter(|&p| p < poll).collect();
    let excess = excess.min(older.len());
    if excess == 0 {
        return;
    }
    let cutoff = *older.select_nth_unstable(excess - 1).1;
    let mut at_cutoff = excess - older[..excess].iter().filter(|&&p| p < cutoff).count();
    seen.retain(|_, p| {
        if *p < cutoff {
            false
        } else if *p == cutoff && at_cutoff > 0 {
            at_cutoff -= 1;
            false
        } else {
            true
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[tokio::test]
    async fn a_zero_poll_interval_is_rejected() {
        let result = NewsStreamBuilder::new()
            .poll_interval(Duration::ZERO)
            .build()
            .await;

        assert!(matches!(
            result,
            Err(FinanceError::InvalidParameter { ref param, .. }) if param == "poll_interval"
        ));
    }

    #[tokio::test]
    async fn add_and_remove_sources_are_accepted() {
        // No network: sources list is empty so the poll tick is a no-op;
        // this only exercises the command channel plumbing.
        let stream = NewsStream::subscribe([]).await.unwrap();
        stream.add_sources([FeedSource::Bloomberg]).await;
        stream.remove_sources([FeedSource::Bloomberg]).await;
        stream.close().await;
    }

    #[tokio::test]
    async fn resubscribe_gives_an_independent_receiver() {
        let stream = NewsStream::subscribe([]).await.unwrap();
        let other = stream.resubscribe();
        drop(other);
        stream.close().await;
    }

    #[tokio::test]
    async fn close_ends_the_stream() {
        let mut stream = NewsStreamBuilder::new()
            .poll_interval(Duration::from_millis(20))
            .build()
            .await
            .unwrap();
        stream.close().await;
        let timeout = tokio::time::timeout(Duration::from_secs(2), stream.next()).await;
        assert!(matches!(timeout, Ok(None)));
    }

    fn entry(link: String) -> FeedEntry {
        FeedEntry {
            title: link.clone(),
            link,
            published_at: None,
            summary: None,
            source: "test".into(),
        }
    }

    #[tokio::test]
    async fn a_poll_larger_than_the_seen_cap_emits_each_entry_once() {
        let total = SEEN_CAP + 50;
        let inner = Subscription::start(total * 4, 32, move |broadcast_tx, command_rx| {
            run_feed_loop(
                vec![FeedSource::Bloomberg],
                Duration::from_millis(5),
                false,
                move |_| async move {
                    Ok((0..total)
                        .map(|i| entry(format!("https://example.com/{i}")))
                        .collect())
                },
                broadcast_tx,
                command_rx,
                total * 4,
            )
        });
        let mut stream = NewsStream { inner };

        let mut emitted = 0;
        let _ = tokio::time::timeout(Duration::from_millis(200), async {
            while let Some(item) = stream.next().await {
                item.unwrap();
                emitted += 1;
            }
        })
        .await;
        stream.close().await;
        assert_eq!(emitted, total);
    }

    #[tokio::test]
    async fn a_poll_larger_than_the_channel_keeps_the_newest_entries() {
        let inner = Subscription::start(4, 32, |broadcast_tx, command_rx| {
            run_feed_loop(
                vec![FeedSource::Bloomberg],
                Duration::from_millis(20),
                false,
                |_| async {
                    Ok((0..6)
                        .map(|i| entry(format!("https://example.com/{i}")))
                        .collect())
                },
                broadcast_tx,
                command_rx,
                4,
            )
        });
        let mut stream = NewsStream { inner };

        let mut links = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(200), async {
            while let Some(item) = stream.next().await {
                links.push(item.unwrap().link);
            }
        })
        .await;
        stream.close().await;
        let expected: Vec<_> = (0..6).map(|i| format!("https://example.com/{i}")).collect();
        assert_eq!(links, expected);
    }

    #[test]
    fn forgetting_drops_the_least_recently_seen_urls_first() {
        let mut seen: HashMap<String, u64> = (0..SEEN_CAP + 3)
            .map(|i| (format!("u{i}"), if i < 5 { 1 } else { 2 }))
            .collect();
        seen.insert("now".into(), 3);
        forget_least_recent(&mut seen, 3);
        assert_eq!(seen.len(), SEEN_CAP);
        assert_eq!(seen.values().filter(|&&p| p == 1).count(), 1);
        assert_eq!(seen.get("now"), Some(&3));
    }

    #[tokio::test]
    async fn a_failed_poll_ends_the_stream_with_its_error() {
        let inner = Subscription::start(CHANNEL_CAPACITY, 32, |broadcast_tx, command_rx| {
            run_feed_loop(
                vec![FeedSource::Bloomberg],
                Duration::from_millis(10),
                false,
                |_| async { Err(FinanceError::invalid_parameter("client", "no TLS backend")) },
                broadcast_tx,
                command_rx,
                CHANNEL_CAPACITY,
            )
        });
        let stream = NewsStream { inner };

        let items: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
            .await
            .expect("stream did not end");
        assert_eq!(items.len(), 1);
        assert!(matches!(
            items[0],
            Err(FinanceError::Stream {
                kind: StreamErrorKind::Connect,
                ..
            })
        ));
    }
}
