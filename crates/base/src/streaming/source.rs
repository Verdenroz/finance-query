//! Pluggable streaming-source abstraction.
//!
//! Separates the provider-specific transport + wire protocol (connect,
//! subscribe, decode) from the generic machinery (reconnection, the
//! subscription set, and the public stream handles). The trait is generic over
//! the item type so price ticks, trade prints, order books and options
//! contracts all reuse one reconnect loop.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{RwLock, broadcast, mpsc, oneshot, watch};
use tracing::{error, info};

use crate::error::{FinanceError, Result, StreamErrorKind};

/// Tells the caller starting a stream that its first session connected.
#[doc(hidden)]
pub struct Ready {
    first: Option<oneshot::Sender<Result<()>>>,
    permanent: bool,
    last_error: watch::Sender<Option<String>>,
}

impl Ready {
    /// Report the connection as established. Only the first call has an effect.
    pub fn signal(&mut self) {
        if let Some(tx) = self.first.take() {
            let _ = tx.send(Ok(()));
        }
    }

    /// Mark the failure being returned as one a retry cannot fix (bad
    /// certificate, rejected credentials). A pending start fails at once; a
    /// started stream ends with it.
    pub fn permanent(&mut self) {
        self.permanent = true;
    }

    fn fail(&mut self, e: FinanceError) {
        if let Some(tx) = self.first.take() {
            let _ = tx.send(Err(e));
        }
    }
}

/// Commands sent to a running streaming session.
#[doc(hidden)]
#[non_exhaustive]
pub enum StreamCommand {
    /// Add symbols to the subscription.
    Subscribe(Vec<String>),
    /// Remove symbols from the subscription.
    Unsubscribe(Vec<String>),
    /// Close the session and stop reconnecting.
    Close,
}

/// A real-time source backing one of the public stream handles.
///
/// Implementations own the transport and wire protocol and push decoded items
/// of type `T` onto `broadcast_tx`. Reconnection and the public stream API are
/// provided generically by [`run_stream_loop`].
#[async_trait::async_trait]
#[doc(hidden)]
pub trait StreamSource<T>: Send + Sync + 'static
where
    T: Clone + Send + 'static,
{
    /// Short identifier for logging (e.g. `"yahoo"`).
    fn id(&self) -> &'static str;

    /// The subscription-set key for `symbol`. A source whose symbols are
    /// case-insensitive folds spellings here; the default keeps it as given.
    fn subscription_key(&self, symbol: &str) -> String {
        symbol.to_string()
    }

    /// Run one connected session until it ends.
    ///
    /// Returns `Ok(())` for a graceful shutdown (a [`StreamCommand::Close`]) and
    /// the loop stops. Returns `Err(..)` for a recoverable disconnect, and the
    /// loop reconnects after a backoff, unless [`Ready::permanent`] was called:
    /// then the error ends the stream. Until `ready` is signalled the retries
    /// are the stream's start, bounded by [`ReconnectConfig`]'s start limits,
    /// and the last `Err` goes to the caller once they run out. The session
    /// should honor `command_rx` for live (un)subscribe and reflect changes
    /// into the shared `subscriptions` set.
    async fn run_session(
        &self,
        subscriptions: &Arc<RwLock<HashSet<String>>>,
        broadcast_tx: &broadcast::Sender<T>,
        command_rx: &mut mpsc::Receiver<StreamCommand>,
        ready: &mut Ready,
    ) -> Result<()>;
}

/// Exponential-backoff-with-jitter configuration for [`run_stream_loop`]'s
/// reconnect delay.
///
/// `base_delay` is the same knob every builder's `.retry(Duration)` method has
/// always exposed, the delay before the first reconnect attempt. Later
/// attempts grow by `multiplier` each time (capped at `max_delay`), with
/// jitter applied so many concurrently-reconnecting streams don't retry in
/// lockstep. `max_attempts` optionally stops the loop from reconnecting
/// forever; `None` (the default) preserves the original "retry forever"
/// behavior. Reaching the first connected session has its own, tighter bound
/// (`start_attempts` within `start_timeout`) so a caller awaiting a stream's
/// start is never held indefinitely.
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub struct ReconnectConfig {
    base_delay: Duration,
    max_delay: Duration,
    multiplier: f64,
    jitter: f64,
    max_attempts: Option<u32>,
    healthy_after: Duration,
    start_attempts: u32,
    start_timeout: Duration,
}

impl ReconnectConfig {
    pub fn new(base_delay: Duration) -> Self {
        Self {
            base_delay,
            max_delay: Duration::from_secs(60),
            multiplier: 2.0,
            jitter: 0.2,
            max_attempts: None,
            healthy_after: Duration::from_secs(60),
            start_attempts: 3,
            start_timeout: Duration::from_secs(30),
        }
    }

    pub fn start_timeout(&self) -> Duration {
        self.start_timeout
    }

    /// Sessions tried before the stream's first connect fails: the start
    /// bound, lowered when `max_attempts` reconnects allow fewer.
    fn start_attempts(&self) -> u32 {
        self.max_attempts.map_or(self.start_attempts, |max| {
            max.saturating_add(1).min(self.start_attempts)
        })
    }

    /// Bound the stream's start. Test hook; production uses 3 attempts
    /// within 30s.
    #[cfg(test)]
    pub fn start_bound(mut self, attempts: u32, timeout: Duration) -> Self {
        self.start_attempts = attempts;
        self.start_timeout = timeout;
        self
    }

    /// Cap the number of consecutive reconnect attempts before the loop gives
    /// up and ends. `None` (the default) retries forever.
    pub fn max_attempts(mut self, max: Option<u32>) -> Self {
        self.max_attempts = max;
        self
    }

    /// How long a session must stay up before its failure resets the attempt
    /// counter. Test hook: production uses the 60s default.
    #[cfg(test)]
    pub fn healthy_after(mut self, healthy_after: Duration) -> Self {
        self.healthy_after = healthy_after;
        self
    }

    /// Delay before the reconnect attempt numbered `attempt` (0-indexed).
    fn delay_for(&self, attempt: u32, seed: &mut u64) -> Duration {
        crate::backoff::BackoffParams {
            base: self.base_delay,
            max: self.max_delay,
            multiplier: self.multiplier,
            jitter: self.jitter,
        }
        .delay_for(attempt, seed)
    }
}

/// Drive a [`StreamSource`] with automatic reconnection until it shuts down.
///
/// Returns the error that ended a started stream: a permanent session failure
/// as the source returned it, or a [`StreamErrorKind::Connect`] error once
/// `max_attempts` reconnects have failed. A close, or every handle dropping,
/// returns `Ok(())`.
///
/// `reconnect` is supplied by the caller rather than hard-coded so builders
/// can tune the base delay and attempt cap without touching sources. A session
/// that stays connected for `healthy_after` is treated as healthy. Its
/// disconnect resets the backoff, so a single brief blip doesn't inherit a
/// long delay accumulated from an earlier outage. That threshold is
/// deliberately independent of `base_delay`: keying it to the (short) base
/// delay would let a source that accepts the connection and then fails a few
/// seconds in (auth rejection, subscription error, idle kill) reset the
/// counter every cycle and reconnect forever despite `max_attempts`.
#[doc(hidden)]
pub async fn run_stream_loop<T>(
    source: Arc<dyn StreamSource<T>>,
    initial_symbols: Vec<String>,
    broadcast_tx: broadcast::Sender<T>,
    mut command_rx: mpsc::Receiver<StreamCommand>,
    reconnect: ReconnectConfig,
    first_session: oneshot::Sender<Result<()>>,
    last_error: watch::Sender<Option<String>>,
) -> Result<()>
where
    T: Clone + Send + 'static,
{
    let initial = initial_symbols.iter().map(|s| source.subscription_key(s));
    let subscriptions = Arc::new(RwLock::new(HashSet::<String>::from_iter(initial)));
    let mut attempt: u32 = 0;
    let mut seed = crate::backoff::seed_from_time();
    let mut ready = Ready {
        first: Some(first_session),
        permanent: false,
        last_error,
    };

    loop {
        let session_start = tokio::time::Instant::now();
        let starting = ready.first.is_some();
        match source
            .run_session(&subscriptions, &broadcast_tx, &mut command_rx, &mut ready)
            .await
        {
            Ok(()) => {
                info!(target: log_target!(), "{} stream closed gracefully", source.id());
                break;
            }
            Err(e) => {
                if starting {
                    ready.last_error.send_replace(Some(e.to_string()));
                }
                let abandoned = ready.first.as_ref().is_some_and(|tx| tx.is_closed());
                if ready.permanent || abandoned {
                    error!(target: log_target!(), "{} stream error: {}, not retrying", source.id(), e);
                    if ready.first.is_none() {
                        return Err(e);
                    }
                    ready.fail(e);
                    break;
                }
                if starting && ready.first.is_none() {
                    attempt = 0;
                }
                if command_rx.is_closed() {
                    break;
                }
                if session_start.elapsed() >= reconnect.healthy_after {
                    attempt = 0;
                }
                if ready.first.is_some() && attempt + 1 >= reconnect.start_attempts() {
                    error!(target: log_target!(),
                        "{} stream error: {}, giving up after {} start attempts",
                        source.id(),
                        e,
                        attempt + 1
                    );
                    ready.fail(e);
                    break;
                }
                if let Some(max) = reconnect.max_attempts
                    && attempt >= max
                {
                    error!(target: log_target!(),
                        "{} stream error: {}, giving up after {} reconnect attempts",
                        source.id(),
                        e,
                        max
                    );
                    return Err(FinanceError::stream(
                        StreamErrorKind::Connect,
                        format!("gave up after {max} reconnect attempts: {e}"),
                    ));
                }
                let delay = reconnect.delay_for(attempt, &mut seed);
                error!(target: log_target!(),
                    "{} stream error: {}, reconnecting in {:.1}s (attempt {})...",
                    source.id(),
                    e,
                    delay.as_secs_f32(),
                    attempt + 1
                );
                if !wait_out_backoff(delay, &mut command_rx, &subscriptions, source.as_ref()).await
                {
                    info!(target: log_target!(), "{} stream closed during backoff", source.id());
                    break;
                }
                attempt += 1;
            }
        }
    }

    Ok(())
}

/// Sleep through a reconnect backoff while still serving commands.
///
/// A session that cannot connect never reads its command channel, so a
/// [`StreamCommand::Close`] sent between attempts would wait for the next
/// successful connect. Subscribes and unsubscribes are applied to the shared
/// set, keyed by the source, so the next session starts with them. Returns
/// `false` when the stream was closed, or every handle dropped, during the wait.
async fn wait_out_backoff<T>(
    delay: Duration,
    command_rx: &mut mpsc::Receiver<StreamCommand>,
    subscriptions: &Arc<RwLock<HashSet<String>>>,
    source: &dyn StreamSource<T>,
) -> bool
where
    T: Clone + Send + 'static,
{
    let sleep = tokio::time::sleep(delay);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            () = &mut sleep => return true,
            command = command_rx.recv() => match command {
                Some(StreamCommand::Close) | None => return false,
                Some(command) => {
                    apply_command(&keyed(source, command), subscriptions).await;
                }
            },
        }
    }
}

/// `command` with its symbols mapped to the source's subscription keys.
#[doc(hidden)]
pub fn keyed<T>(source: &dyn StreamSource<T>, command: StreamCommand) -> StreamCommand
where
    T: Clone + Send + 'static,
{
    let keys = |symbols: Vec<String>| symbols.iter().map(|s| source.subscription_key(s)).collect();
    match command {
        StreamCommand::Subscribe(symbols) => StreamCommand::Subscribe(keys(symbols)),
        StreamCommand::Unsubscribe(symbols) => StreamCommand::Unsubscribe(keys(symbols)),
        other => other,
    }
}

/// Apply a [`StreamCommand`] to the shared subscription set.
///
/// Returns the symbols that actually changed state, so sources only send
/// wire-level (un)subscribes for real deltas. `Close` returns `None`.
#[doc(hidden)]
pub async fn apply_command(
    command: &StreamCommand,
    subscriptions: &Arc<RwLock<HashSet<String>>>,
) -> Option<Vec<String>> {
    match command {
        StreamCommand::Subscribe(symbols) => {
            let mut subs = subscriptions.write().await;
            Some(
                symbols
                    .iter()
                    .filter(|s| subs.insert((*s).clone()))
                    .cloned()
                    .collect(),
            )
        }
        StreamCommand::Unsubscribe(symbols) => {
            let mut subs = subscriptions.write().await;
            Some(
                symbols
                    .iter()
                    .filter(|s| subs.remove(*s))
                    .cloned()
                    .collect(),
            )
        }
        StreamCommand::Close => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::streaming::handle::SourceStream;
    use crate::streaming::update::PriceUpdate;
    use futures::StreamExt;
    use std::sync::atomic::{AtomicU32, Ordering};

    async fn subscribe<S, I>(
        source: Arc<dyn StreamSource<PriceUpdate>>,
        symbols: I,
        reconnect: ReconnectConfig,
    ) -> Result<SourceStream<PriceUpdate>>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        SourceStream::start(
            source,
            symbols.into_iter().map(Into::into).collect(),
            reconnect,
            1024,
        )
        .await
    }

    /// A network-free source that emits one synthetic update per subscribed
    /// symbol, then stays alive until a Close command.
    struct MockSource;

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for MockSource {
        fn id(&self) -> &'static str {
            "mock"
        }

        async fn run_session(
            &self,
            subscriptions: &Arc<RwLock<HashSet<String>>>,
            broadcast_tx: &broadcast::Sender<PriceUpdate>,
            command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            ready.signal();
            let subs: Vec<String> = subscriptions.read().await.iter().cloned().collect();
            for sym in subs {
                let update = PriceUpdate {
                    symbol: sym,
                    price: Some(42.0),
                    ..Default::default()
                };
                let _ = broadcast_tx.send(update);
            }
            while let Some(cmd) = command_rx.recv().await {
                if matches!(cmd, StreamCommand::Close) {
                    return Ok(());
                }
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn pluggable_source_delivers_updates() {
        let mut stream = subscribe(
            Arc::new(MockSource),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(50)),
        )
        .await
        .unwrap();

        let update = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("timed out waiting for update")
            .expect("stream ended without an update")
            .unwrap();

        assert_eq!(update.symbol, "AAPL");
        assert_eq!(update.price, Some(42.0));
        stream.close().await;
    }

    #[tokio::test]
    async fn apply_command_reports_only_real_deltas() {
        let subs = Arc::new(RwLock::new(HashSet::from(["AAPL".to_string()])));

        let added = apply_command(
            &StreamCommand::Subscribe(vec!["AAPL".into(), "NVDA".into()]),
            &subs,
        )
        .await;
        assert_eq!(added, Some(vec!["NVDA".to_string()]));

        let removed = apply_command(
            &StreamCommand::Unsubscribe(vec!["NVDA".into(), "TSLA".into()]),
            &subs,
        )
        .await;
        assert_eq!(removed, Some(vec!["NVDA".to_string()]));

        assert!(apply_command(&StreamCommand::Close, &subs).await.is_none());
    }

    /// A source whose session always fails immediately, for exercising the
    /// reconnect loop's `max_attempts` cap without waiting on real timeouts.
    struct AlwaysFailSource;

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for AlwaysFailSource {
        fn id(&self) -> &'static str {
            "always-fail"
        }

        async fn run_session(
            &self,
            _subscriptions: &Arc<RwLock<HashSet<String>>>,
            _broadcast_tx: &broadcast::Sender<PriceUpdate>,
            _command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            ready.signal();
            Err(FinanceError::stream(StreamErrorKind::Connect, "boom"))
        }
    }

    /// A source whose session survives briefly, then fails: the shape that
    /// used to defeat `max_attempts` by resetting the counter every cycle.
    struct BrieflyUpThenFailSource;

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for BrieflyUpThenFailSource {
        fn id(&self) -> &'static str {
            "briefly-up"
        }

        async fn run_session(
            &self,
            _subscriptions: &Arc<RwLock<HashSet<String>>>,
            _broadcast_tx: &broadcast::Sender<PriceUpdate>,
            _command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            ready.signal();
            tokio::time::sleep(Duration::from_millis(20)).await;
            Err(FinanceError::stream(StreamErrorKind::Connect, "dropped"))
        }
    }

    struct NeverConnectsSource {
        permanent: bool,
        attempts: AtomicU32,
        connects_on: u32,
    }

    impl NeverConnectsSource {
        fn new(permanent: bool, connects_on: u32) -> Arc<Self> {
            Arc::new(Self {
                permanent,
                attempts: AtomicU32::new(0),
                connects_on,
            })
        }
    }

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for NeverConnectsSource {
        fn id(&self) -> &'static str {
            "never-connects"
        }

        async fn run_session(
            &self,
            _subscriptions: &Arc<RwLock<HashSet<String>>>,
            _broadcast_tx: &broadcast::Sender<PriceUpdate>,
            command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            if self.attempts.fetch_add(1, Ordering::SeqCst) + 1 >= self.connects_on {
                ready.signal();
                command_rx.recv().await;
                return Ok(());
            }
            if self.permanent {
                ready.permanent();
            }
            Err(FinanceError::stream(StreamErrorKind::Connect, "refused"))
        }
    }

    #[tokio::test]
    async fn exhausted_first_connect_attempts_return_the_error() {
        let source = NeverConnectsSource::new(false, u32::MAX);
        let result = subscribe(
            source.clone(),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)).start_bound(2, Duration::from_secs(30)),
        )
        .await;

        assert!(matches!(
            result,
            Err(FinanceError::Stream { kind: StreamErrorKind::Connect, context }) if context == "refused"
        ));
        assert_eq!(source.attempts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn one_reconnect_allows_a_second_start_session() {
        let stream = subscribe(
            NeverConnectsSource::new(false, 2),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)).max_attempts(Some(1)),
        )
        .await;

        assert!(stream.is_ok());
    }

    #[tokio::test]
    async fn zero_reconnect_cap_fails_the_first_connect() {
        let result = subscribe(
            NeverConnectsSource::new(false, u32::MAX),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)).max_attempts(Some(0)),
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn cancelled_start_stops_retrying() {
        let source = NeverConnectsSource::new(false, u32::MAX);
        let start = subscribe(
            source.clone(),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(5))
                .start_bound(1000, Duration::from_secs(30)),
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(30), start)
                .await
                .is_err()
        );

        tokio::time::sleep(Duration::from_millis(100)).await;
        let settled = source.attempts.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(source.attempts.load(Ordering::SeqCst), settled);
    }

    struct HangingSource;

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for HangingSource {
        fn id(&self) -> &'static str {
            "hanging"
        }

        async fn run_session(
            &self,
            _subscriptions: &Arc<RwLock<HashSet<String>>>,
            _broadcast_tx: &broadcast::Sender<PriceUpdate>,
            _command_rx: &mut mpsc::Receiver<StreamCommand>,
            _ready: &mut Ready,
        ) -> Result<()> {
            std::future::pending().await
        }
    }

    #[tokio::test]
    async fn start_is_bounded_when_the_source_never_answers() {
        let result = subscribe(
            Arc::new(HangingSource),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1))
                .start_bound(3, Duration::from_millis(50)),
        )
        .await;

        assert!(matches!(
            result,
            Err(FinanceError::Stream {
                kind: StreamErrorKind::Connect,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn first_connect_retries_until_a_session_connects() {
        let source = NeverConnectsSource::new(false, 2);
        let stream = subscribe(
            source.clone(),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)).max_attempts(Some(3)),
        )
        .await;

        assert!(stream.is_ok());
        assert_eq!(source.attempts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn permanent_first_connect_failure_is_not_retried() {
        let source = NeverConnectsSource::new(true, u32::MAX);
        let result = subscribe(
            source.clone(),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)).max_attempts(Some(5)),
        )
        .await;

        assert!(result.is_err());
        assert_eq!(source.attempts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_session_shorter_than_healthy_after_still_counts_toward_max_attempts() {
        // Sessions last ~20ms: longer than base_delay but well short of
        // healthy_after, so the attempt counter must keep climbing.
        let reconnect = ReconnectConfig::new(Duration::from_millis(1))
            .max_attempts(Some(2))
            .healthy_after(Duration::from_secs(60));
        let mut stream = subscribe(
            Arc::new(BrieflyUpThenFailSource),
            Vec::<String>::new(),
            reconnect,
        )
        .await
        .unwrap();

        let ended = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
        assert!(
            matches!(
                ended,
                Ok(Some(Err(FinanceError::Stream {
                    kind: StreamErrorKind::Connect,
                    ..
                })))
            ),
            "stream should have given up, not reconnected forever"
        );
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn reconnect_loop_gives_up_after_max_attempts() {
        let reconnect = ReconnectConfig::new(Duration::from_millis(1)).max_attempts(Some(2));
        let mut stream = subscribe(Arc::new(AlwaysFailSource), Vec::<String>::new(), reconnect)
            .await
            .unwrap();

        let ended = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
        assert!(
            matches!(&ended, Ok(Some(Err(FinanceError::Stream { kind: StreamErrorKind::Connect, context })))
                if context == "gave up after 2 reconnect attempts: Stream connection failed: boom"),
            "stream should have ended with the spent budget, got {ended:?}"
        );
        assert!(stream.next().await.is_none());
    }

    struct RevokedSource;

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for RevokedSource {
        fn id(&self) -> &'static str {
            "revoked"
        }

        async fn run_session(
            &self,
            _subscriptions: &Arc<RwLock<HashSet<String>>>,
            broadcast_tx: &broadcast::Sender<PriceUpdate>,
            _command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            ready.signal();
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = broadcast_tx.send(PriceUpdate::default());
            ready.permanent();
            Err(FinanceError::authentication_failed("key revoked"))
        }
    }

    #[tokio::test]
    async fn a_permanent_failure_after_start_ends_every_receiver_with_it() {
        let mut stream = subscribe(
            Arc::new(RevokedSource),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)),
        )
        .await
        .unwrap();
        let mut other = stream.resubscribe();

        for receiver in [&mut stream, &mut other] {
            let items: Vec<_> = tokio::time::timeout(Duration::from_secs(5), receiver.collect())
                .await
                .expect("stream did not end");
            assert_eq!(items.len(), 2);
            assert!(items[0].is_ok());
            assert!(matches!(
                &items[1],
                Err(FinanceError::AuthenticationFailed { context, .. }) if context == "key revoked"
            ));
        }
    }

    #[tokio::test]
    async fn close_ends_the_stream_without_an_error() {
        let stream = subscribe(
            Arc::new(MockSource),
            ["AAPL"],
            ReconnectConfig::new(Duration::from_millis(1)),
        )
        .await
        .unwrap();
        stream.close().await;

        let items: Vec<_> = tokio::time::timeout(Duration::from_secs(5), stream.collect())
            .await
            .expect("stream did not end");
        assert!(items.iter().all(Result::is_ok), "{items:?}");
    }

    #[tokio::test]
    async fn close_during_a_reconnect_backoff_ends_the_stream() {
        // The session drops after ~20ms and the backoff is far longer than
        // the test, so only a close served during the wait can end it.
        let stream = subscribe(
            Arc::new(BrieflyUpThenFailSource),
            Vec::<String>::new(),
            ReconnectConfig::new(Duration::from_secs(30)),
        )
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        stream.close().await;

        let items: Vec<_> = tokio::time::timeout(Duration::from_secs(2), stream.collect())
            .await
            .expect("close during backoff did not end the stream");
        assert!(items.iter().all(Result::is_ok), "{items:?}");
    }

    /// Folds its subscription set and keys to upper case, like a source with
    /// case-insensitive symbols, and records each session's set. The first
    /// session drops after ~20ms.
    #[derive(Default)]
    struct CaseFoldingSource {
        sessions: std::sync::Mutex<Vec<HashSet<String>>>,
    }

    #[async_trait::async_trait]
    impl StreamSource<PriceUpdate> for CaseFoldingSource {
        fn id(&self) -> &'static str {
            "case-folding"
        }

        fn subscription_key(&self, symbol: &str) -> String {
            symbol.to_uppercase()
        }

        async fn run_session(
            &self,
            subscriptions: &Arc<RwLock<HashSet<String>>>,
            _broadcast_tx: &broadcast::Sender<PriceUpdate>,
            command_rx: &mut mpsc::Receiver<StreamCommand>,
            ready: &mut Ready,
        ) -> Result<()> {
            let set: HashSet<String> = {
                let mut subs = subscriptions.write().await;
                *subs = subs.drain().map(|s| s.to_uppercase()).collect();
                subs.clone()
            };
            let first = {
                let mut sessions = self.sessions.lock().unwrap();
                sessions.push(set);
                sessions.len() == 1
            };
            ready.signal();
            if first {
                tokio::time::sleep(Duration::from_millis(20)).await;
                return Err(FinanceError::stream(StreamErrorKind::Connect, "dropped"));
            }
            while let Some(cmd) = command_rx.recv().await {
                if matches!(cmd, StreamCommand::Close) {
                    break;
                }
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn an_unsubscribe_during_backoff_uses_the_sources_key() {
        let source = Arc::new(CaseFoldingSource::default());
        let stream = subscribe(
            Arc::clone(&source) as Arc<dyn StreamSource<PriceUpdate>>,
            ["AAPL", "MSFT"],
            ReconnectConfig::new(Duration::from_millis(300)),
        )
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        stream.remove(["aapl"]).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        stream.close().await;

        let sessions = source.sessions.lock().unwrap();
        assert_eq!(sessions.len(), 2, "{sessions:?}");
        assert_eq!(sessions[1], HashSet::from(["MSFT".to_string()]));
    }

    #[test]
    fn reconnect_config_delay_grows_and_caps() {
        let reconnect = ReconnectConfig::new(Duration::from_secs(1));
        let mut seed = 1u64;
        // Default max_delay is 60s with 20% jitter: no sample may exceed 72s.
        for attempt in 0..12 {
            let delay = reconnect.delay_for(attempt, &mut seed);
            assert!(
                delay <= Duration::from_secs(72),
                "attempt {attempt}: {delay:?}"
            );
        }
        // Deep into the attempt sequence the delay must be pinned near the
        // cap (>= 60s * 0.8), not still climbing toward it from the 1s base.
        let late = reconnect.delay_for(20, &mut seed);
        assert!(
            late >= Duration::from_secs(48),
            "expected the delay capped near max_delay, got {late:?}"
        );
    }
}
