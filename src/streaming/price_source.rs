use crate::error::Result;
use std::sync::Arc;
use std::time::Duration;

use super::client::{PriceStream, RECONNECT_BACKOFF_SECS};
use super::source::{ReconnectConfig, StreamSource};
use super::update::PriceUpdate;
use super::yahoo::YahooStreamSource;

/// Which upstream backend a [`PriceStream`] connects to.
///
/// Yahoo multiplexes every asset class onto one connection; Massive runs a
/// separate cluster per asset class, so its variant carries the class to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PriceSource {
    /// Yahoo Finance WebSocket — keyless, all asset classes (default).
    #[default]
    Yahoo,
    /// Massive real-time cluster for one asset class. Requires the
    /// `massive` feature and the `MASSIVE_API_KEY` environment variable set.
    #[cfg(feature = "massive")]
    Massive(crate::AssetClass),
}

/// Builder for creating price streams with custom configuration
pub struct PriceStreamBuilder {
    symbols: Vec<String>,
    retry_delay: Duration,
    max_reconnect_attempts: Option<u32>,
    source: PriceSource,
}

impl PriceStreamBuilder {
    /// Create a new builder
    pub fn new() -> Self {
        Self {
            symbols: Vec::new(),
            retry_delay: Duration::from_secs(RECONNECT_BACKOFF_SECS),
            max_reconnect_attempts: None,
            source: PriceSource::Yahoo,
        }
    }

    /// Choose the upstream backend (default: [`PriceSource::Yahoo`]).
    ///
    /// # Example
    ///
    /// ```no_run
    /// # #[cfg(feature = "massive")]
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// use finance_query::AssetClass;
    /// use finance_query::streaming::{PriceSource, PriceStreamBuilder};
    ///
    /// let stream = PriceStreamBuilder::new()
    ///     .symbols(["BTC-USD"])
    ///     .source(PriceSource::Massive(AssetClass::Crypto))
    ///     .build()
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn source(mut self, source: PriceSource) -> Self {
        self.source = source;
        self
    }

    /// Add symbols to subscribe to
    pub fn symbols<S, I>(mut self, symbols: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        self.symbols.extend(symbols.into_iter().map(Into::into));
        self
    }

    /// Set the base delay before the first reconnection attempt (default:
    /// 3s). Later attempts grow exponentially from this, capped and
    /// jittered — see [`Self::max_reconnect_attempts`] to also cap how many
    /// attempts are made.
    pub fn retry(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    /// Cap the number of consecutive reconnect attempts before the stream
    /// gives up and ends (default: unlimited, i.e. retry forever).
    pub fn max_reconnect_attempts(mut self, max: u32) -> Self {
        self.max_reconnect_attempts = Some(max);
        self
    }

    /// Build and start the price stream using the configured source.
    ///
    /// # Errors
    ///
    /// Returns [`FinanceError::Stream`](crate::FinanceError::Stream) of kind `Connect` when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials
    /// ([`FinanceError::AuthenticationFailed`](crate::FinanceError::AuthenticationFailed)),
    /// return at once. Once started, a dropped or server-closed
    /// connection reconnects in the background under the configured policy,
    /// and a failure the stream cannot recover from arrives as its last item.
    pub async fn build(self) -> Result<PriceStream> {
        let source: Arc<dyn StreamSource<PriceUpdate>> = match self.source {
            PriceSource::Yahoo => Arc::new(YahooStreamSource),
            #[cfg(feature = "massive")]
            PriceSource::Massive(class) => Arc::new(super::massive::MassivePriceSource::new(class)),
        };
        let reconnect =
            ReconnectConfig::new(self.retry_delay).max_attempts(self.max_reconnect_attempts);
        PriceStream::subscribe_with_source(source, self.symbols, reconnect).await
    }
}

impl Default for PriceStreamBuilder {
    fn default() -> Self {
        Self::new()
    }
}
