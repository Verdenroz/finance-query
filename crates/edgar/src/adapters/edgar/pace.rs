//! Even spacing of SEC requests, slower while SEC pushes back.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::providers::Provider;
use std::sync::{Mutex as SyncMutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep_until};

/// The slowest repeated push-back gets: a tenth of the configured rate.
const MAX_SLOWDOWN: f64 = 10.0;

/// Each answered request multiplies the slowdown by this until it is gone.
const RECOVERY: f64 = 0.99;

/// The first pause after push-back. Each further one in a row doubles it.
const FIRST_PAUSE: Duration = Duration::from_secs(1);

const MAX_PAUSE: Duration = Duration::from_secs(600);

/// A pause longer than this fails the request instead of holding the caller.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

pub(super) struct Pace {
    interval: Duration,
    /// When the next request may start. Held while waiting, so callers go in turn.
    next: Mutex<Option<Instant>>,
    push_back: SyncMutex<PushBack>,
}

struct PushBack {
    paused_until: Option<Instant>,
    slowdown: f64,
    in_a_row: u32,
}

impl Pace {
    pub(super) fn new(requests_per_minute: u32) -> Self {
        Self {
            interval: Duration::from_secs(60) / requests_per_minute.max(1),
            next: Mutex::new(None),
            push_back: SyncMutex::new(PushBack {
                paused_until: None,
                slowdown: 1.0,
                in_a_row: 0,
            }),
        }
    }

    /// Wait for this request's turn.
    ///
    /// # Errors
    ///
    /// [`FinanceError::RateLimited`] while SEC's push-back asks for a long pause.
    pub(super) async fn acquire(&self) -> Result<()> {
        let mut next = self.next.lock().await;
        loop {
            let now = Instant::now();
            let paused_until = self.push_back().paused_until.filter(|until| *until > now);
            if let Some(until) = paused_until
                && until - now > LONGEST_WAIT
            {
                return Err(
                    FinanceError::rate_limited(Some(until - now)).with_provider(Provider::Edgar)
                );
            }
            match next.max(paused_until).filter(|start| *start > now) {
                Some(start) => sleep_until(start).await,
                None => {
                    *next = Some(now + self.interval.mul_f64(self.push_back().slowdown));
                    return Ok(());
                }
            }
        }
    }

    /// SEC refused a request for coming too fast and asked for `delay`.
    ///
    /// Requests already in flight are refused together, so a refusal that
    /// lands during a pause counts as part of the same push-back.
    pub(super) fn refused(&self, delay: Duration) {
        let now = Instant::now();
        let mut state = self.push_back();
        let paused = state.paused_until.is_some_and(|until| until > now);
        let mut pause = delay.min(MAX_PAUSE);
        if !paused {
            let doubled = FIRST_PAUSE.saturating_mul(1 << state.in_a_row.min(9));
            pause = pause.max(doubled.min(MAX_PAUSE));
            state.in_a_row = state.in_a_row.saturating_add(1);
            state.slowdown = (state.slowdown * 2.0).min(MAX_SLOWDOWN);
        }
        state.paused_until = state.paused_until.max(Some(now + pause));
    }

    pub(super) fn answered(&self) {
        let mut state = self.push_back();
        state.slowdown = (state.slowdown * RECOVERY).max(1.0);
        state.in_a_row = 0;
    }

    fn push_back(&self) -> MutexGuard<'_, PushBack> {
        self.push_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    async fn time_of<T>(work: impl Future<Output = T>) -> Duration {
        let started = Instant::now();
        work.await;
        started.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_is_spread_evenly() {
        let pace = Pace::new(600);
        let spent = time_of(futures::future::join_all((0..21).map(|_| pace.acquire()))).await;
        assert_eq!(spent.as_millis(), 2_000);
    }

    #[tokio::test(start_paused = true)]
    async fn an_abandoned_wait_costs_no_turn() {
        let pace = Arc::new(Pace::new(60));
        pace.acquire().await.unwrap();
        for _ in 0..5 {
            let abandoned = tokio::time::timeout(Duration::from_millis(1), pace.acquire()).await;
            assert!(abandoned.is_err());
        }
        assert!(time_of(pace.acquire()).await < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn push_back_pauses_then_halves_the_rate_until_answers_restore_it() {
        let pace = Pace::new(600);
        pace.refused(Duration::from_secs(3));
        assert_eq!(time_of(pace.acquire()).await.as_secs(), 3);
        assert_eq!(time_of(pace.acquire()).await.as_millis(), 200);

        for _ in 0..100 {
            pace.answered();
        }
        pace.acquire().await.unwrap();
        assert_eq!(time_of(pace.acquire()).await.as_millis(), 100);
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_push_back_doubles_the_pause() {
        let pace = Pace::new(600);
        for expected in [1, 2, 4, 8] {
            pace.refused(Duration::ZERO);
            assert_eq!(time_of(pace.acquire()).await.as_secs(), expected);
        }
        pace.answered();
        pace.refused(Duration::ZERO);
        assert_eq!(time_of(pace.acquire()).await.as_secs(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn requests_refused_together_count_once() {
        let pace = Pace::new(600);
        for _ in 0..4 {
            pace.refused(Duration::from_secs(1));
        }
        assert_eq!(time_of(pace.acquire()).await.as_secs(), 1);
        assert_eq!(time_of(pace.acquire()).await.as_millis(), 200);
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_block_fails_at_once_and_says_how_long_is_left() {
        let pace = Pace::new(600);
        pace.refused(Duration::from_secs(600));
        tokio::time::advance(Duration::from_secs(100)).await;

        let error = pace.acquire().await.unwrap_err();
        assert_eq!(error.retry_after(), Some(Duration::from_secs(500)));

        tokio::time::advance(Duration::from_secs(500)).await;
        assert!(pace.acquire().await.is_ok());
    }
}
