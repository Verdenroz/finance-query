use finance_query_base::error::Result;
use std::sync::Arc;
use std::time::Duration;

use super::MassiveOptionsSource;
use finance_query_base::support::streaming::handle::{
    RECONNECT_BACKOFF, SourceStream, stream_builder, stream_handle,
};
use finance_query_base::support::streaming::options::OptionContractUpdate;
use finance_query_base::support::streaming::source::ReconnectConfig;

/// Channel capacity — a wide chain fans out many contracts per tick.
const CHANNEL_CAPACITY: usize = 2048;

/// Default interval between greeks/open-interest snapshot refreshes.
const DEFAULT_GREEKS_REFRESH: Duration = Duration::from_secs(60);

stream_handle! {
    /// A live subscription to one or more options chains.
    ///
    /// Subscribe by underlying (`"AAPL"`) to follow the whole chain, or by full
    /// OCC symbol (`"O:AAPL250117C00150000"`) to follow single contracts.
    /// Requires the `massive` feature and the `MASSIVE_API_KEY` environment
    /// variable set.
    ///
    /// # Example
    ///
    /// ```text
    /// use finance_query::streaming::OptionsChainStream;
    /// use futures::StreamExt;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut stream = OptionsChainStream::subscribe(["AAPL"]).await?;
    ///
    /// while let Some(contract) = stream.next().await {
    ///     let contract = contract?;
    ///     println!("{} {:?}/{:?}", contract.symbol, contract.bid, contract.ask);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    OptionsChainStream(OptionContractUpdate);
    add: add_underlyings = "Add underlyings or contracts to the subscription.",
    remove: remove_underlyings = "Remove underlyings or contracts from the subscription.",
}

impl OptionsChainStream {
    /// Subscribe to the chains of the given underlyings.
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
    pub async fn subscribe<S, I>(underlyings: I) -> Result<Self>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        OptionsChainStreamBuilder::new()
            .underlyings(underlyings)
            .build()
            .await
    }
}

/// Builder for an [`OptionsChainStream`].
pub struct OptionsChainStreamBuilder {
    underlyings: Vec<String>,
    retry_delay: Duration,
    max_reconnect_attempts: Option<u32>,
    greeks_refresh: Option<Duration>,
}

impl OptionsChainStreamBuilder {
    /// Create a builder with no symbols and default timings.
    pub fn new() -> Self {
        Self {
            underlyings: Vec::new(),
            retry_delay: RECONNECT_BACKOFF,
            max_reconnect_attempts: None,
            greeks_refresh: Some(DEFAULT_GREEKS_REFRESH),
        }
    }

    /// Interval between greeks/open-interest snapshot refreshes.
    ///
    /// `None` disables them, leaving only WebSocket bid/ask/last (one REST
    /// call per underlying per interval otherwise). Default: 60s.
    pub fn greeks_refresh(mut self, interval: Option<Duration>) -> Self {
        self.greeks_refresh = interval;
        self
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
    pub async fn build(self) -> Result<OptionsChainStream> {
        let source = Arc::new(MassiveOptionsSource::new(self.greeks_refresh));
        let reconnect =
            ReconnectConfig::new(self.retry_delay).max_attempts(self.max_reconnect_attempts);
        Ok(OptionsChainStream {
            inner: SourceStream::start(source, self.underlyings, reconnect, CHANNEL_CAPACITY)
                .await?,
        })
    }
}

stream_builder!(
    OptionsChainStreamBuilder,
    underlyings = "Add underlyings (or full OCC contract symbols) to follow."
);
