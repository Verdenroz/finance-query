//! Generic broadcast-channel-backed `Stream` subscription primitive.
//!
//! A background task owns a data source and pushes items onto a `broadcast`
//! channel; a command channel lets the public handle send live control
//! messages into that task. [`Subscription::resubscribe`] hands out
//! additional broadcast receivers so multiple consumers can share one
//! background task.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};

use futures::stream::Stream;
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

use crate::error::{FinanceError, Result, StreamErrorKind};
use crate::providers::Provider;

struct SubscriptionHandle<T, C> {
    command_tx: mpsc::Sender<C>,
    // A spare *receiver*, not a sender: minting new receivers via
    // `resubscribe()` needs some existing subscription to branch off of, but
    // a sender held here would keep the channel open even after the
    // background task drops its own sender, and the stream would never end.
    resubscribe_source: broadcast::Receiver<T>,
    failure: Arc<OnceLock<FinanceError>>,
}

/// A `Stream<Item = Result<T>>` backed by a broadcast channel, plus a command
/// channel of type `C` for driving the background task that produces items.
///
/// When the task ends with an error, every receiver yields that error once
/// and then ends. A receiver that falls more than the broadcast capacity
/// behind yields a [`StreamErrorKind::Lagged`] error and carries on.
pub(crate) struct Subscription<T, C> {
    inner: BroadcastStream<T>,
    handle: Arc<SubscriptionHandle<T, C>>,
    ended: bool,
}

impl<T, C> Subscription<T, C>
where
    T: Clone + Send + 'static,
    C: Send + 'static,
{
    /// Start a new subscription: spawns `run` as a background task wired to
    /// fresh broadcast/command channels.
    ///
    /// `run` is handed the broadcast sender (to publish items) and the
    /// command receiver (to react to live control messages); it owns the
    /// data source for as long as the task runs. An `Err` it returns is the
    /// stream's terminal error.
    pub(crate) fn start<F, Fut>(broadcast_capacity: usize, command_capacity: usize, run: F) -> Self
    where
        F: FnOnce(broadcast::Sender<T>, mpsc::Receiver<C>) -> Fut,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let (broadcast_tx, broadcast_rx) = broadcast::channel(broadcast_capacity);
        let (command_tx, command_rx) = mpsc::channel(command_capacity);
        let resubscribe_source = broadcast_tx.subscribe();
        let failure = Arc::new(OnceLock::new());

        // Held until the failure is recorded, so no receiver sees the channel
        // close before the error is there to yield.
        let open = broadcast_tx.clone();
        let task = run(broadcast_tx, command_rx);
        let slot = Arc::clone(&failure);
        tokio::spawn(async move {
            if let Err(e) = task.await {
                let _ = slot.set(e);
            }
            drop(open);
        });

        let handle = Arc::new(SubscriptionHandle {
            command_tx,
            resubscribe_source,
            failure,
        });

        Subscription {
            inner: BroadcastStream::new(broadcast_rx),
            handle,
            ended: false,
        }
    }

    /// Create a new receiver sharing this subscription's background task.
    pub(crate) fn resubscribe(&self) -> Self {
        Subscription {
            inner: BroadcastStream::new(self.handle.resubscribe_source.resubscribe()),
            handle: Arc::clone(&self.handle),
            ended: false,
        }
    }

    /// Send a command to the background task (best-effort, dropped if the
    /// task has already ended).
    pub(crate) async fn send(&self, command: C) {
        let _ = self.handle.command_tx.send(command).await;
    }
}

impl<T, C> Stream for Subscription<T, C>
where
    T: Clone + Send + 'static,
{
    type Item = Result<T>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match Pin::new(&mut self.inner).poll_next(cx) {
            Poll::Ready(Some(Ok(item))) => Poll::Ready(Some(Ok(item))),
            Poll::Ready(Some(Err(BroadcastStreamRecvError::Lagged(skipped)))) => {
                Poll::Ready(Some(Err(FinanceError::stream(
                    StreamErrorKind::Lagged,
                    format!("skipped {skipped} updates"),
                ))))
            }
            Poll::Ready(None) if self.ended => Poll::Ready(None),
            Poll::Ready(None) => {
                self.ended = true;
                Poll::Ready(self.handle.failure.get().map(|e| Err(replay(e))))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

/// A copy of the error that ended a stream, for each receiver to yield.
///
/// `FinanceError` is not `Clone`; the variants a stream ends with are copied
/// exactly, anything else keeps its message.
fn replay(e: &FinanceError) -> FinanceError {
    let attributed = |error: FinanceError, provider: Option<Provider>| match provider {
        Some(p) => error.with_provider(p),
        None => error,
    };
    match e {
        FinanceError::Stream { kind, context } => FinanceError::stream(*kind, context.clone()),
        FinanceError::AuthenticationFailed { provider, context } => attributed(
            FinanceError::authentication_failed(context.clone()),
            *provider,
        ),
        FinanceError::NotEntitled { provider, context } => {
            attributed(FinanceError::not_entitled(context.clone()), *provider)
        }
        FinanceError::ProviderNotConfigured { provider, env_var } => {
            FinanceError::provider_not_configured(*provider, env_var.clone())
        }
        other => FinanceError::stream(StreamErrorKind::Closed, other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    #[tokio::test]
    async fn a_receiver_that_falls_behind_yields_lagged_and_carries_on() {
        let mut stream = Subscription::<u32, ()>::start(2, 1, |tx, _commands| async move {
            for i in 0..5 {
                let _ = tx.send(i);
            }
            Ok(())
        });

        let lag = stream.next().await.unwrap().unwrap_err();
        assert!(matches!(
            &lag,
            FinanceError::Stream { kind: StreamErrorKind::Lagged, context } if context == "skipped 3 updates"
        ));
        assert_eq!(stream.next().await.unwrap().unwrap(), 3);
        assert_eq!(stream.next().await.unwrap().unwrap(), 4);
        assert!(stream.next().await.is_none());
    }
}
