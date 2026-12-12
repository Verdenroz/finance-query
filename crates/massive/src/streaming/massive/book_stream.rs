use finance_query_base::error::Result;
use std::sync::Arc;
use std::time::Duration;

use super::MassiveBookSource;
use finance_query_base::support::streaming::book::OrderBookUpdate;
use finance_query_base::support::streaming::handle::{
    RECONNECT_BACKOFF, SourceStream, stream_builder, stream_handle,
};
use finance_query_base::support::streaming::source::ReconnectConfig;

/// Channel capacity — book updates are large but less frequent than prints.
const CHANNEL_CAPACITY: usize = 1024;

stream_handle! {
    /// A subscription to level-2 order-book depth.
    ///
    /// Backed by Massive's crypto level-2 feed (`XL2`) — the one cluster that
    /// publishes depth — so pairs are crypto pairs (`"BTC-USD"`). Requires the
    /// `massive` feature and the `MASSIVE_API_KEY` environment variable set.
    ///
    /// # Example
    ///
    /// ```text
    /// use finance_query::streaming::DepthStream;
    /// use futures::StreamExt;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut books = DepthStream::subscribe(["BTC-USD"]).await?;
    ///
    /// while let Some(book) = books.next().await {
    ///     let book = book?;
    ///     println!("{} spread {:?}", book.symbol, book.spread());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    DepthStream(OrderBookUpdate);
    add: add_pairs = "Add pairs to the subscription.",
    remove: remove_pairs = "Remove pairs from the subscription.",
}

impl DepthStream {
    /// Subscribe to depth updates for the given crypto pairs.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::Stream`](finance_query_base::error::FinanceError::Stream) of kind `Connect` when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials
    /// ([`FinanceError::AuthenticationFailed`](finance_query_base::error::FinanceError::AuthenticationFailed)),
    /// return at once. Once started, a dropped or server-closed
    /// connection reconnects in the background under the configured policy,
    /// and a failure the stream cannot recover from arrives as its last item.
    pub async fn subscribe<S, I>(pairs: I) -> Result<Self>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        DepthStreamBuilder::new().pairs(pairs).build().await
    }
}

/// Builder for a [`DepthStream`].
pub struct DepthStreamBuilder {
    pairs: Vec<String>,
    retry_delay: Duration,
    max_reconnect_attempts: Option<u32>,
}

impl DepthStreamBuilder {
    /// Create a builder with no pairs.
    pub fn new() -> Self {
        Self {
            pairs: Vec::new(),
            retry_delay: RECONNECT_BACKOFF,
            max_reconnect_attempts: None,
        }
    }

    /// Build and start the stream.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::Stream`](finance_query_base::error::FinanceError::Stream) of kind `Connect` when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials
    /// ([`FinanceError::AuthenticationFailed`](finance_query_base::error::FinanceError::AuthenticationFailed)),
    /// return at once. Once started, a dropped or server-closed
    /// connection reconnects in the background under the configured policy,
    /// and a failure the stream cannot recover from arrives as its last item.
    pub async fn build(self) -> Result<DepthStream> {
        let reconnect =
            ReconnectConfig::new(self.retry_delay).max_attempts(self.max_reconnect_attempts);
        Ok(DepthStream {
            inner: SourceStream::start(
                Arc::new(MassiveBookSource),
                self.pairs,
                reconnect,
                CHANNEL_CAPACITY,
            )
            .await?,
        })
    }
}

stream_builder!(
    DepthStreamBuilder,
    pairs = "Add crypto pairs to subscribe to."
);
