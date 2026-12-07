use finance_query_yahoo::adapters::yahoo::session::LazySession;
use std::sync::Arc;

/// Opaque handle to a shared Yahoo Finance client session.
///
/// Allows multiple `Ticker` and [`Tickers`](crate::Tickers) instances to share
/// one authenticated session, avoiding redundant auth handshakes.
///
/// Obtain via `Ticker::client_handle` or [`Tickers::client_handle`](crate::Tickers::client_handle), then
/// pass to other builders via `.client(handle)`.
///
/// # Example
///
/// ```no_run
/// use finance_query::Ticker;
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// let aapl = Ticker::new("AAPL").await?;
/// let handle = aapl.client_handle()?;
///
/// let msft = Ticker::builder("MSFT").client(handle.clone()).build().await?;
/// let googl = Ticker::builder("GOOGL").client(handle).build().await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct ClientHandle(pub(crate) Arc<LazySession>);
