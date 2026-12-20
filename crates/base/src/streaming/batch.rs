//! Batched delivery for any streaming subscription.
//!
//! A consumer watching N symbols normally receives N separate messages per
//! tick. [`Batched`] coalesces whatever arrived inside a time window into one
//! `Vec`, cutting per-message overhead for wide watchlists. It is a plain
//! `Stream` adapter, so it composes with every handle in this module instead
//! of being a per-stream delivery mode.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use futures::stream::Stream;
use tokio_stream::adapters::ChunksTimeout;

use crate::error::Result;

/// Default cap on items per batch when none is given.
const DEFAULT_MAX_BATCH: usize = 512;

/// A stream that yields `Result<Vec<T>>` batches collected over a time window.
///
/// A batch is emitted when the window since the batch's first item elapses, or
/// as soon as `max_items` is reached, whichever comes first. Empty batches are
/// never emitted, and any partial batch is flushed when the source ends. An
/// error from the source is yielded on its own, after the items that preceded
/// it and before the items that followed it in the same window.
///
/// Boxed rather than a plain newtype so the handle stays `Unpin`. Callers
/// `.next()` it directly, without pinning it first.
pub struct Batched<S>
where
    S: Stream,
{
    inner: Pin<Box<ChunksTimeout<S>>>,
    /// The rest of a window that an error split, delivered before the next.
    pending: VecDeque<S::Item>,
}

// Nothing is pinned structurally: `inner` is already boxed and `pending` is
// only moved by value, so the handle is `Unpin` whatever the item type.
impl<S> Unpin for Batched<S> where S: Stream {}

impl<S> Batched<S>
where
    S: Stream,
{
    /// Batch `inner` over `window`, emitting early once `max_items` accumulate.
    pub fn new(inner: S, window: Duration, max_items: usize) -> Self {
        // Scoped: a module-level import would collide with `futures::StreamExt`.
        use tokio_stream::StreamExt as _;

        Self {
            // `chunks_timeout` panics on a zero cap; a zero-sized batch is
            // meaningless, so clamp rather than propagate the panic.
            inner: Box::pin(inner.chunks_timeout(max_items.max(1), window)),
            pending: VecDeque::new(),
        }
    }
}

impl<S, T> Stream for Batched<S>
where
    S: Stream<Item = Result<T>>,
{
    type Item = Result<Vec<T>>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.pending.is_empty() {
            let Some(chunk) = std::task::ready!(this.inner.as_mut().poll_next(cx)) else {
                return Poll::Ready(None);
            };
            this.pending.extend(chunk);
        }
        let mut items = Vec::with_capacity(this.pending.len());
        while let Some(item) = this.pending.pop_front() {
            match item {
                Ok(item) => items.push(item),
                Err(e) if items.is_empty() => return Poll::Ready(Some(Err(e))),
                Err(e) => {
                    // Yield the items before the error now; the error and the
                    // items after it go out on the next polls.
                    this.pending.push_front(Err(e));
                    break;
                }
            }
        }
        Poll::Ready(Some(Ok(items)))
    }
}

/// Adds [`batched`](StreamBatchExt::batched) to every stream of results.
///
/// # Example
///
/// ```no_run
/// use finance_query::streaming::{PriceStream, StreamBatchExt};
/// use futures::StreamExt;
/// use std::time::Duration;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let mut batches = PriceStream::subscribe(["AAPL", "NVDA", "TSLA"])
///     .await?
///     .batched(Duration::from_millis(250));
///
/// while let Some(batch) = batches.next().await {
///     let batch = batch?;
///     println!("{} updates in this window", batch.len());
/// }
/// # Ok(())
/// # }
/// ```
pub trait StreamBatchExt<T>: Stream<Item = Result<T>> + Sized + Unpin {
    /// Coalesce items arriving within `window` into one `Vec` (max 512 items).
    fn batched(self, window: Duration) -> Batched<Self> {
        Batched::new(self, window, DEFAULT_MAX_BATCH)
    }

    /// Same as [`batched`](Self::batched) with an explicit per-batch cap.
    fn batched_with_capacity(self, window: Duration, max_items: usize) -> Batched<Self> {
        Batched::new(self, window, max_items)
    }
}

impl<S, T> StreamBatchExt<T> for S where S: Stream<Item = Result<T>> + Sized + Unpin {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{FinanceError, StreamErrorKind};
    use futures::StreamExt;
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::ReceiverStream;

    #[tokio::test]
    async fn window_coalesces_items_into_one_batch() {
        let (tx, rx) = mpsc::channel(16);
        let mut batched = ReceiverStream::new(rx).batched(Duration::from_millis(60));

        for i in 0..5 {
            tx.send(Ok(i)).await.unwrap();
        }

        let batch = tokio::time::timeout(Duration::from_secs(2), batched.next())
            .await
            .expect("timed out")
            .expect("stream ended")
            .unwrap();
        assert_eq!(batch, vec![0, 1, 2, 3, 4]);
        drop(tx);
    }

    #[tokio::test]
    async fn max_items_flushes_before_the_window_elapses() {
        let (tx, rx) = mpsc::channel(16);
        let mut batched = ReceiverStream::new(rx).batched_with_capacity(Duration::from_secs(30), 2);

        for i in 0..4 {
            tx.send(Ok(i)).await.unwrap();
        }

        // Would block for 30s if the size cap were not honored.
        let batch = tokio::time::timeout(Duration::from_secs(2), batched.next())
            .await
            .expect("timed out")
            .expect("stream ended")
            .unwrap();
        assert_eq!(batch, vec![0, 1]);
        drop(tx);
    }

    #[tokio::test]
    async fn partial_batch_is_flushed_when_the_source_ends() {
        let (tx, rx) = mpsc::channel(16);
        let mut batched = ReceiverStream::new(rx).batched(Duration::from_secs(30));
        tx.send(Ok(7)).await.unwrap();
        drop(tx);

        let batch = tokio::time::timeout(Duration::from_secs(2), batched.next())
            .await
            .expect("timed out")
            .expect("stream ended")
            .unwrap();
        assert_eq!(batch, vec![7]);

        let end = tokio::time::timeout(Duration::from_secs(2), batched.next())
            .await
            .expect("timed out");
        assert!(end.is_none());
    }

    #[tokio::test]
    async fn empty_batches_are_never_emitted() {
        let (tx, rx) = mpsc::channel::<Result<u8>>(1);
        let mut batched = ReceiverStream::new(rx).batched(Duration::from_millis(20));

        let idle = tokio::time::timeout(Duration::from_millis(150), batched.next()).await;
        assert!(idle.is_err(), "idle source must not emit empty batches");
        drop(tx);
    }

    #[tokio::test]
    async fn an_error_follows_the_items_before_it() {
        let (tx, rx) = mpsc::channel(16);
        let mut batched = ReceiverStream::new(rx).batched(Duration::from_millis(60));
        tx.send(Ok(1)).await.unwrap();
        tx.send(Err(FinanceError::stream(StreamErrorKind::Closed, "gone")))
            .await
            .unwrap();
        drop(tx);

        assert_eq!(batched.next().await.unwrap().unwrap(), vec![1]);
        assert!(matches!(
            batched.next().await,
            Some(Err(FinanceError::Stream { .. }))
        ));
        assert!(batched.next().await.is_none());
    }

    #[tokio::test]
    async fn items_after_an_error_in_the_same_window_are_delivered() {
        let (tx, rx) = mpsc::channel(16);
        let mut batched = ReceiverStream::new(rx).batched(Duration::from_millis(60));
        tx.send(Err(FinanceError::stream(StreamErrorKind::Closed, "blip")))
            .await
            .unwrap();
        tx.send(Ok(1)).await.unwrap();
        tx.send(Ok(2)).await.unwrap();
        tx.send(Err(FinanceError::stream(StreamErrorKind::Closed, "again")))
            .await
            .unwrap();
        tx.send(Ok(3)).await.unwrap();
        drop(tx);

        assert!(matches!(batched.next().await, Some(Err(_))));
        assert_eq!(batched.next().await.unwrap().unwrap(), vec![1, 2]);
        assert!(matches!(batched.next().await, Some(Err(_))));
        assert_eq!(batched.next().await.unwrap().unwrap(), vec![3]);
        assert!(batched.next().await.is_none());
    }
}
