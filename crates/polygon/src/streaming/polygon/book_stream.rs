use std::sync::Arc;
use std::time::Duration;

use super::PolygonBookSource;
use crate::streaming::book::OrderBookUpdate;
use crate::streaming::client::StreamResult;
use crate::streaming::handle::{RECONNECT_BACKOFF, SourceStream, stream_builder, stream_handle};
use crate::streaming::source::ReconnectConfig;

/// Channel capacity — book updates are large but less frequent than prints.
const CHANNEL_CAPACITY: usize = 1024;

stream_handle! {
    /// A subscription to level-2 order-book depth.
    ///
    /// Backed by Polygon's crypto level-2 feed (`XL2`) — the one cluster that
    /// publishes depth — so pairs are crypto pairs (`"BTC-USD"`). Requires the
    /// `polygon` feature and the `POLYGON_API_KEY` environment variable set.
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
    /// Returns [`StreamError::ConnectionFailed`](crate::streaming::client::StreamError::ConnectionFailed) when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials, return at
    /// once. Once started, drops reconnect in the background under the
    /// configured policy.
    pub async fn subscribe<S, I>(pairs: I) -> StreamResult<Self>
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
    /// Returns [`StreamError::ConnectionFailed`](crate::streaming::client::StreamError::ConnectionFailed) when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials, return at
    /// once. Once started, drops reconnect in the background under the
    /// configured policy.
    pub async fn build(self) -> StreamResult<DepthStream> {
        let reconnect =
            ReconnectConfig::new(self.retry_delay).max_attempts(self.max_reconnect_attempts);
        Ok(DepthStream {
            inner: SourceStream::start(
                Arc::new(PolygonBookSource),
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
