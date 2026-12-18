use finance_query_base::error::Result;
use std::sync::Arc;
use std::time::Duration;

use super::{AssetClass, MassiveTradeSource};
use finance_query_base::support::streaming::handle::{
    RECONNECT_BACKOFF, SourceStream, stream_builder, stream_handle,
};
use finance_query_base::support::streaming::source::ReconnectConfig;
use finance_query_base::support::streaming::trades::TradeTick;

/// Channel capacity: trade prints are the highest-volume feed here.
const CHANNEL_CAPACITY: usize = 4096;

stream_handle! {
    /// A subscription to every trade print for the given symbols.
    ///
    /// Requires the `massive` feature and the `MASSIVE_API_KEY` environment
    /// variable set.
    /// This is a companion to `finance_query::streaming::PriceStream`, not a
    /// replacement: most consumers want the coalesced tick.
    ///
    /// # Example
    ///
    /// ```text
    /// use finance_query::streaming::TradeStream;
    /// use futures::StreamExt;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// let mut trades = TradeStream::subscribe(["AAPL"]).await?;
    ///
    /// while let Some(trade) = trades.next().await {
    ///     let trade = trade?;
    ///     println!("{} {:?} @ {}", trade.symbol, trade.size, trade.price);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    TradeStream(TradeTick);
    add: add_symbols = "Add symbols to the subscription.",
    remove: remove_symbols = "Remove symbols from the subscription.",
}

impl TradeStream {
    /// Subscribe to US equity trade prints for the given symbols.
    ///
    /// # Errors
    ///
    /// Returns `FinanceError::Stream` of kind `Connect` when the first
    /// connection cannot be made: it makes up to 3 attempts within 30
    /// seconds (`max_reconnect_attempts` + 1 when that is fewer), waiting the
    /// configured backoff between them. Failures a retry cannot
    /// fix, such as an invalid certificate or rejected credentials
    /// (`FinanceError::AuthenticationFailed`),
    /// return at once. Once started, a dropped or server-closed
    /// connection reconnects in the background under the configured policy,
    /// and a failure the stream cannot recover from arrives as its last item.
    pub async fn subscribe<S, I>(symbols: I) -> Result<Self>
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        TradeStreamBuilder::new().symbols(symbols).build().await
    }
}

/// Builder for a [`TradeStream`].
pub struct TradeStreamBuilder {
    symbols: Vec<String>,
    asset_class: AssetClass,
    retry_delay: Duration,
    max_reconnect_attempts: Option<u32>,
}

impl TradeStreamBuilder {
    /// Create a builder defaulting to US equities.
    pub fn new() -> Self {
        Self {
            symbols: Vec::new(),
            asset_class: AssetClass::Stocks,
            retry_delay: RECONNECT_BACKOFF,
            max_reconnect_attempts: None,
        }
    }

    /// Choose the asset class (default: [`AssetClass::Stocks`]).
    ///
    /// Forex and indices publish no per-trade prints; those classes are
    /// rejected at [`build`](Self::build).
    pub fn asset_class(mut self, class: AssetClass) -> Self {
        self.asset_class = class;
        self
    }

    /// Build and start the stream.
    ///
    /// # Errors
    ///
    /// Returns `FinanceError::InvalidParameter` for `asset_class` when the
    /// chosen asset class has no trade feed, and `FinanceError::Stream` of
    /// kind `Connect` when the first connection cannot be made: it makes up
    /// to 3 attempts within 30 seconds (`max_reconnect_attempts` + 1 when
    /// that is fewer), waiting the configured backoff between them. Failures
    /// a retry cannot fix, such as an invalid certificate or rejected credentials
    /// (`FinanceError::AuthenticationFailed`),
    /// return at once. Once started, a dropped or server-closed
    /// connection reconnects in the background under the configured policy,
    /// and a failure the stream cannot recover from arrives as its last item.
    pub async fn build(self) -> Result<TradeStream> {
        let source = Arc::new(MassiveTradeSource::new(self.asset_class)?);
        let reconnect =
            ReconnectConfig::new(self.retry_delay).max_attempts(self.max_reconnect_attempts);
        Ok(TradeStream {
            inner: SourceStream::start(source, self.symbols, reconnect, CHANNEL_CAPACITY).await?,
        })
    }
}

stream_builder!(TradeStreamBuilder, symbols = "Add symbols to subscribe to.");

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::error::FinanceError;

    #[tokio::test]
    async fn classes_without_trade_prints_are_rejected() {
        for class in [AssetClass::Forex, AssetClass::Indices] {
            let Err(error) = TradeStreamBuilder::new()
                .symbols(["X"])
                .asset_class(class)
                .build()
                .await
            else {
                panic!("{class:?} built a trade stream");
            };
            assert!(
                matches!(&error, FinanceError::InvalidParameter { param, .. } if param == "asset_class"),
                "{error:?}"
            );
        }
    }
}
