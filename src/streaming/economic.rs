//! Economic-release streaming.
//!
//! Macro data has no push transport: series are revised on a publication
//! calendar, so this is a poll loop that emits a purpose-built
//! [`SeriesUpdate`] only when a series' latest observation actually
//! changes, rather than pushing an unrelated price-tick shape.

use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc};
use tracing::warn;

use super::handle::{SourceStream, stream_handle};
use super::source::StreamCommand;
use crate::error::{FinanceError, Result};
use crate::providers::{Capability, Operation, Provider, ProviderSet, solo_set};

/// Default interval between polls of all subscribed series.
const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(900);

/// Channel capacity: macro releases are rare compared to price ticks.
const CHANNEL_CAPACITY: usize = 128;

/// Concurrent FRED polls per tick: the adapter's own limiter still paces
/// them, and this only stops one slow series from serialising the rest.
const POLL_CONCURRENCY: usize = 8;

/// A newly published (or revised) observation for an economic series.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "dataframe", derive(crate::ToDataFrame))]
#[cfg_attr(feature = "dataframe", dataframe(crate = "crate"))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SeriesUpdate {
    /// Series identifier (e.g. `"FEDFUNDS"`, `"CPIAUCSL"`).
    pub series_id: String,
    /// Observation date as `YYYY-MM-DD`.
    #[cfg_attr(feature = "dataframe", dataframe(date))]
    #[serde(with = "finance_query_base::support::common::dates::iso_date")]
    pub date: NaiveDate,
    /// Newly published value, or `None` when the source reports a gap.
    pub value: Option<f64>,
    /// Value this release replaced: the prior observation, or the prior value
    /// for the same date when the release is a revision.
    pub previous_value: Option<f64>,
    /// `true` when the same observation date was re-published with a new value.
    pub revision: bool,
    /// Unix timestamp (seconds) at which this release was observed.
    #[cfg_attr(feature = "dataframe", dataframe(datetime = "s"))]
    pub observed_at: i64,
}

/// Fetches the latest observation for a series.
///
/// A trait rather than a direct FRED call so the poll loop can be exercised
/// without a socket.
#[async_trait::async_trait]
pub(crate) trait ReleaseSource: Send + Sync + 'static {
    async fn latest(&self, series_id: &str) -> Result<Option<(NaiveDate, Option<f64>)>>;
}

/// Latest observation of one series, carried with its id.
type Polled = (String, Result<Option<(NaiveDate, Option<f64>)>>);

stream_handle! {
    /// A continuous subscription to economic-series releases.
    ///
    /// Polls each subscribed series on an interval (15 minutes by default) and
    /// yields a [`SeriesUpdate`] only when the latest observation is new or
    /// revised. Requires the `fred` feature and
    /// [`fred::init`](crate::fred::init) or `FRED_API_KEY`.
    ///
    /// A series id FRED does not know yields no error and no updates. A failed
    /// poll is logged and retried on the next interval, unless FRED
    /// rejected it for credentials or plan
    /// ([`FinanceError::AuthenticationFailed`], [`FinanceError::NotEntitled`],
    /// [`FinanceError::ProviderNotConfigured`]): the stream yields that error
    /// and ends.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use finance_query::streaming::EconomicStream;
    /// use futures::StreamExt;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut stream = EconomicStream::subscribe(["FEDFUNDS", "CPIAUCSL"]).await?;
    ///
    /// while let Some(release) = stream.next().await {
    ///     let release = release?;
    ///     println!("{} = {:?} ({})", release.series_id, release.value, release.date);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    EconomicStream(SeriesUpdate);
    add: add_series = "Add series to the subscription.",
    remove: remove_series = "Remove series from the subscription.",
}

impl EconomicStream {
    /// Subscribe to the given series, polling every 15 minutes.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::ProviderNotConfigured`](crate::FinanceError::ProviderNotConfigured)
    /// if no FRED API key is configured.
    pub async fn subscribe<S, I>(series: I) -> Result<Self>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        EconomicStreamBuilder::new().series(series).build().await
    }

    pub(crate) fn start(
        source: Arc<dyn ReleaseSource>,
        series: Vec<String>,
        poll_interval: Duration,
    ) -> Self {
        EconomicStream {
            inner: SourceStream::spawn(CHANNEL_CAPACITY, move |broadcast_tx, command_rx| {
                run_economic_loop(source, series, poll_interval, broadcast_tx, command_rx)
            }),
        }
    }
}

/// Builder for an [`EconomicStream`] with a custom poll interval.
pub struct EconomicStreamBuilder {
    series: Vec<String>,
    poll_interval: Duration,
}

impl EconomicStreamBuilder {
    /// Create a builder with no series and the default 15-minute interval.
    pub fn new() -> Self {
        Self {
            series: Vec::new(),
            poll_interval: DEFAULT_POLL_INTERVAL,
        }
    }

    /// Add series identifiers to poll.
    pub fn series<S, I>(mut self, series: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        self.series.extend(series.into_iter().map(Into::into));
        self
    }

    /// Set the interval between polls (default: 15 minutes).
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
    /// Returns [`FinanceError::InvalidParameter`](crate::FinanceError::InvalidParameter)
    /// if the poll interval is zero, and
    /// [`FinanceError::ProviderNotConfigured`](crate::FinanceError::ProviderNotConfigured)
    /// if no FRED API key is configured.
    pub async fn build(self) -> Result<EconomicStream> {
        if self.poll_interval.is_zero() {
            return Err(FinanceError::invalid_parameter(
                "poll_interval",
                "must be greater than zero",
            ));
        }
        let providers = solo_set(Provider::Fred, Capability::ECONOMIC)?;
        if let Some(fred) = providers.adapter(Provider::Fred) {
            fred.initialize().await?;
        }
        Ok(EconomicStream::start(
            Arc::new(DefaultReleaseSource { providers }),
            self.series,
            self.poll_interval,
        ))
    }
}

impl Default for EconomicStreamBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// FRED-backed release source.
struct DefaultReleaseSource {
    providers: ProviderSet,
}

#[async_trait::async_trait]
impl ReleaseSource for DefaultReleaseSource {
    async fn latest(&self, series_id: &str) -> Result<Option<(NaiveDate, Option<f64>)>> {
        // Only the newest observation matters here; the full series is decades
        // of rows to discard.
        let observation = self
            .providers
            .fetch(Capability::ECONOMIC, |p| {
                let p = p.clone();
                async move {
                    p.as_economic()
                        .ok_or_else(|| p.not_supported(Operation::EconomicLatestObservation))?
                        .fetch_economic_latest_observation(series_id)
                        .await
                }
            })
            .await?;
        Ok(observation.map(|o| (o.date, o.value)))
    }
}

/// Last observation seen per series, used to detect new vs. revised releases.
#[derive(Clone)]
struct LastSeen {
    date: NaiveDate,
    value: Option<f64>,
}

/// Poll one series, carrying its id through so results can be reordered.
async fn poll_one(source: Arc<dyn ReleaseSource>, id: String) -> Polled {
    let observation = source.latest(&id).await;
    (id, observation)
}

/// Poll every subscribed series concurrently.
///
/// A serial loop would hold the poll arm for N round-trips, during which the
/// loop cannot service subscribe/unsubscribe commands.
async fn poll_all(source: &Arc<dyn ReleaseSource>, series: &[String]) -> Vec<Polled> {
    let mut polls = Vec::with_capacity(series.len());
    for id in series {
        polls.push(poll_one(Arc::clone(source), id.clone()));
    }
    futures::stream::iter(polls)
        .buffer_unordered(POLL_CONCURRENCY)
        .collect()
        .await
}

async fn run_economic_loop(
    source: Arc<dyn ReleaseSource>,
    initial_series: Vec<String>,
    poll_interval: Duration,
    broadcast_tx: broadcast::Sender<SeriesUpdate>,
    mut command_rx: mpsc::Receiver<StreamCommand>,
) -> Result<()> {
    let mut series: Vec<String> = initial_series;
    let mut seen: HashMap<String, LastSeen> = HashMap::new();

    let mut ticker = tokio::time::interval(poll_interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                record(poll_all(&source, &series).await, &mut seen, &broadcast_tx)?;
            }
            cmd = command_rx.recv() => {
                match cmd {
                    Some(StreamCommand::Subscribe(added)) => {
                        let mut new = Vec::new();
                        for id in added {
                            if !series.contains(&id) && !new.contains(&id) {
                                new.push(id);
                            }
                        }
                        // Seed the baseline now: a release before the next tick would otherwise be lost.
                        record(poll_all(&source, &new).await, &mut seen, &broadcast_tx)?;
                        series.extend(new);
                    }
                    Some(StreamCommand::Unsubscribe(removed)) => {
                        series.retain(|id| !removed.contains(id));
                        for id in removed {
                            seen.remove(&id);
                        }
                    }
                    Some(StreamCommand::Close) | None => return Ok(()),
                    Some(_) => {}
                }
            }
        }
    }
}

/// Fold polled observations into `seen`, emitting the ones that changed.
fn record(
    polls: Vec<Polled>,
    seen: &mut HashMap<String, LastSeen>,
    broadcast_tx: &broadcast::Sender<SeriesUpdate>,
) -> Result<()> {
    for (id, observation) in polls {
        let (date, value) = match observation {
            Ok(Some(observation)) => observation,
            Ok(None) => continue,
            Err(e) if ends_stream(&e) => return Err(e),
            Err(e) => {
                warn!(target: module_path!(), "economic stream poll failed for {id}: {e}");
                continue;
            }
        };
        let release = classify(&id, date, value, seen.get(&id));
        seen.insert(id, LastSeen { date, value });
        if let Some(release) = release {
            let _ = broadcast_tx.send(release);
        }
    }
    Ok(())
}

/// A poll failure that the next poll would repeat.
fn ends_stream(e: &FinanceError) -> bool {
    matches!(
        e,
        FinanceError::AuthenticationFailed { .. }
            | FinanceError::NotEntitled { .. }
            | FinanceError::ProviderNotConfigured { .. }
    )
}

/// Decide whether an observation is worth emitting.
///
/// The first poll of a series only records a baseline: emitting there would
/// report every subscribe as a fresh release.
fn classify(
    series_id: &str,
    date: NaiveDate,
    value: Option<f64>,
    previous: Option<&LastSeen>,
) -> Option<SeriesUpdate> {
    let previous = previous?;
    let revision = previous.date == date;
    if revision && previous.value == value {
        return None;
    }
    Some(SeriesUpdate {
        series_id: series_id.to_string(),
        date,
        value,
        previous_value: previous.value,
        revision,
        observed_at: chrono::Utc::now().timestamp(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn day(value: &str) -> NaiveDate {
        value.parse().unwrap()
    }

    /// Canned source: returns a scripted observation per poll, no network.
    struct ScriptedSource {
        observations: Vec<(NaiveDate, Option<f64>)>,
        calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl ReleaseSource for ScriptedSource {
        async fn latest(&self, _series_id: &str) -> Result<Option<(NaiveDate, Option<f64>)>> {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.observations.get(idx).cloned())
        }
    }

    /// Fails every poll with `failure`, counting the attempts.
    struct FailingSource {
        failure: fn() -> FinanceError,
        calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl ReleaseSource for FailingSource {
        async fn latest(&self, _series_id: &str) -> Result<Option<(NaiveDate, Option<f64>)>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err((self.failure)())
        }
    }

    #[tokio::test]
    async fn a_zero_poll_interval_is_rejected() {
        let result = EconomicStreamBuilder::new()
            .series(["FEDFUNDS"])
            .poll_interval(Duration::ZERO)
            .build()
            .await;

        assert!(matches!(
            result,
            Err(FinanceError::InvalidParameter { ref param, .. }) if param == "poll_interval"
        ));
    }

    #[test]
    fn first_observation_only_sets_a_baseline() {
        assert!(classify("FEDFUNDS", day("2026-01-01"), Some(5.0), None).is_none());
    }

    #[test]
    fn unchanged_observation_is_not_a_release() {
        let last = LastSeen {
            date: day("2026-01-01"),
            value: Some(5.0),
        };
        assert!(classify("FEDFUNDS", day("2026-01-01"), Some(5.0), Some(&last)).is_none());
    }

    #[test]
    fn same_date_with_a_new_value_is_a_revision() {
        let last = LastSeen {
            date: day("2026-01-01"),
            value: Some(5.0),
        };
        let release = classify("FEDFUNDS", day("2026-01-01"), Some(5.25), Some(&last)).unwrap();
        assert!(release.revision);
        assert_eq!(release.previous_value, Some(5.0));
        assert_eq!(release.value, Some(5.25));
    }

    #[test]
    fn a_new_date_is_a_fresh_release() {
        let last = LastSeen {
            date: day("2026-01-01"),
            value: Some(5.0),
        };
        let release = classify("FEDFUNDS", day("2026-02-01"), Some(5.5), Some(&last)).unwrap();
        assert!(!release.revision);
        assert_eq!(release.date, day("2026-02-01"));
    }

    #[cfg(feature = "dataframe")]
    #[test]
    fn series_update_columns() {
        use finance_query_base::models::dataframe_test_util::columns;

        let expected = [
            "series_id:str",
            "date:date",
            "value:f64",
            "previous_value:f64",
            "revision:bool",
            "observed_at:datetime[μs, UTC]",
        ];
        let row = SeriesUpdate {
            series_id: "FEDFUNDS".into(),
            date: day("2024-01-01"),
            value: None,
            previous_value: None,
            revision: false,
            observed_at: 0,
        };
        let df = row.to_dataframe().unwrap();
        assert_eq!(columns(&df), expected);
        assert_eq!(df.height(), 1);

        let empty = SeriesUpdate::vec_to_dataframe(&[]).unwrap();
        assert_eq!(columns(&empty), expected);
        assert_eq!(empty.height(), 0);
    }

    #[tokio::test]
    async fn poll_loop_emits_only_changed_observations() {
        let source = Arc::new(ScriptedSource {
            observations: vec![
                (day("2026-01-01"), Some(5.0)),
                (day("2026-01-01"), Some(5.0)),
                (day("2026-02-01"), Some(5.5)),
            ],
            calls: AtomicUsize::new(0),
        });

        let mut stream = EconomicStream::start(
            source,
            vec!["FEDFUNDS".to_string()],
            Duration::from_millis(10),
        );

        let release = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("timed out")
            .expect("stream ended")
            .unwrap();
        assert_eq!(release.date, day("2026-02-01"));
        assert_eq!(release.previous_value, Some(5.0));
        stream.close().await;
    }

    /// Reports value 1.0 until two minutes in, then a revised 2.0.
    struct RevisedAfterTwoMinutes {
        start: tokio::time::Instant,
    }

    #[async_trait::async_trait]
    impl ReleaseSource for RevisedAfterTwoMinutes {
        async fn latest(&self, _series_id: &str) -> Result<Option<(NaiveDate, Option<f64>)>> {
            let value = if self.start.elapsed() < Duration::from_secs(120) {
                1.0
            } else {
                2.0
            };
            Ok(Some((day("2026-01-01"), Some(value))))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_release_between_adding_a_series_and_the_next_poll_is_emitted() {
        let source = Arc::new(RevisedAfterTwoMinutes {
            start: tokio::time::Instant::now(),
        });
        let mut stream = EconomicStream::start(source, Vec::new(), Duration::from_secs(900));

        tokio::time::sleep(Duration::from_secs(60)).await;
        stream.add_series(["FEDFUNDS"]).await;

        let release = tokio::time::timeout(Duration::from_secs(2400), stream.next())
            .await
            .expect("no release emitted")
            .expect("stream ended")
            .unwrap();
        assert_eq!(release.value, Some(2.0));
        assert_eq!(release.previous_value, Some(1.0));
        let next = tokio::time::timeout(Duration::from_secs(2400), stream.next()).await;
        assert!(next.is_err(), "{next:?}");
        stream.close().await;
    }

    #[tokio::test]
    async fn close_ends_the_stream() {
        let source = Arc::new(ScriptedSource {
            observations: Vec::new(),
            calls: AtomicUsize::new(0),
        });
        let mut stream = EconomicStream::start(source, Vec::new(), Duration::from_millis(10));
        stream.close().await;
        let ended = tokio::time::timeout(Duration::from_secs(2), stream.next()).await;
        assert!(matches!(ended, Ok(None)));
    }

    #[tokio::test]
    async fn a_rejected_credential_ends_the_stream_with_its_error() {
        let source = Arc::new(FailingSource {
            failure: || {
                FinanceError::authentication_failed("bad key").with_provider(Provider::Fred)
            },
            calls: AtomicUsize::new(0),
        });
        let stream = EconomicStream::start(
            source,
            vec!["FEDFUNDS".to_string()],
            Duration::from_millis(10),
        );

        let items: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
            .await
            .expect("stream did not end");
        assert_eq!(items.len(), 1);
        assert!(matches!(
            items[0],
            Err(FinanceError::AuthenticationFailed { .. })
        ));
    }

    #[tokio::test]
    async fn other_poll_failures_are_retried() {
        let source = Arc::new(FailingSource {
            failure: || {
                FinanceError::timeout(Duration::from_millis(1)).with_provider(Provider::Fred)
            },
            calls: AtomicUsize::new(0),
        });
        let mut stream = EconomicStream::start(
            Arc::clone(&source) as Arc<dyn ReleaseSource>,
            vec!["FEDFUNDS".to_string()],
            Duration::from_millis(10),
        );

        let idle = tokio::time::timeout(Duration::from_millis(100), stream.next()).await;
        assert!(idle.is_err(), "a transient failure must not end the stream");
        assert!(source.calls.load(Ordering::SeqCst) > 1);
        stream.close().await;
    }
}
