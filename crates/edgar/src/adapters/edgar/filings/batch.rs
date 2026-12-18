//! Failure handling and pacing for calls that read several filings.

use std::future::Future;

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use futures::stream::{self, StreamExt, TryStreamExt};

/// EDGAR allows 10 req/sec; each filing costs two, so stay well under.
const CONCURRENCY: usize = 4;

/// Read each filing in order with at most [`CONCURRENCY`] in flight.
///
/// A missing or unreadable filing is skipped. The call fails when no filing
/// was read, and on any other error such as a rate block.
pub(crate) async fn read_each<I, T, F, Fut>(filings: I, mut read: F) -> Result<Vec<T>>
where
    I: IntoIterator,
    F: FnMut(I::Item) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let results: Vec<Result<T>> = stream::iter(filings)
        .map(|filing| {
            let fetch = read(filing);
            async move { skippable(fetch.await) }
        })
        .buffered(CONCURRENCY)
        .try_collect()
        .await?;
    readable(results)
}

/// Split one filing's result. The outer error ends the whole call; the inner
/// one is a filing that is missing or unreadable, which the caller can skip.
fn skippable<T>(result: Result<T>) -> Result<Result<T>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(FinanceError::SymbolNotFound { context, .. }) => {
            Ok(Err(FinanceError::provider_error(Provider::Edgar, context)))
        }
        Err(err @ (FinanceError::Json { .. } | FinanceError::ResponseStructure { .. })) => {
            Ok(Err(err))
        }
        Err(err) => Err(err),
    }
}

/// Every filing that was read, or the first filing's error when none was.
fn readable<T>(filings: Vec<Result<T>>) -> Result<Vec<T>> {
    let read = filings.iter().any(Result::is_ok);
    let mut values = Vec::new();
    for filing in filings {
        match filing {
            Ok(value) => values.push(value),
            Err(err) if !read => return Err(err),
            Err(_) => {}
        }
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn reads_at_most_concurrency_filings_at_once() {
        let in_flight = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);

        let read = read_each(0..10, |n| {
            let (in_flight, peak) = (&in_flight, &peak);
            async move {
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(5)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                Ok(n)
            }
        })
        .await
        .unwrap();

        assert_eq!(read, (0..10).collect::<Vec<_>>());
        assert_eq!(peak.load(Ordering::SeqCst), CONCURRENCY);
    }
}
