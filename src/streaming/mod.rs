//! Real-time price streaming with pluggable provider backends.
//!
//! This module provides a Stream-based API for receiving real-time price updates,
//! similar to Kotlin Flow or Rx observables.
//!
//! # Overview
//!
//! [`PriceStream`] yields a [`PriceUpdate`] per tick from the backend named by
//! [`PriceSource`]: Yahoo by default, or a Massive cluster with the `massive`
//! feature, chosen through [`PriceStreamBuilder::source`]. Every backend
//! reconnects and resubscribes on its own after a dropped connection.
//!
//! # Example
//!
//! ```no_run
//! use finance_query::streaming::PriceStream;
//! use futures::StreamExt;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! // Subscribe to symbols
//! let mut stream = PriceStream::subscribe(["AAPL", "NVDA", "TSLA"]).await?;
//!
//! // Process updates as they arrive
//! while let Some(price) = stream.next().await {
//!     let price = price?;
//!     let Some(last) = price.price else { continue };
//!     match price.change_percent {
//!         Some(change) => println!("{}: ${last:.2} ({change:+.2}%)", price.symbol),
//!         None => println!("{}: ${last:.2}", price.symbol),
//!     }
//! }
//! # Ok(())
//! # }
//! ```

pub use finance_query_base::streaming::*;
pub(crate) use finance_query_base::support::streaming::{handle, source, update};
pub use finance_query_edgar::streaming::edgar::{FilingStream, FilingStreamBuilder};
pub(crate) use finance_query_yahoo::streaming::yahoo;

#[cfg(feature = "massive")]
use finance_query_massive::streaming::massive;
mod client;
#[cfg(feature = "fred")]
mod economic;
mod price_source;

pub use client::PriceStream;
#[cfg(feature = "fred")]
pub use economic::{EconomicStream, EconomicStreamBuilder, SeriesUpdate};
#[cfg(feature = "massive")]
pub use massive::{
    DepthStream, DepthStreamBuilder, OptionsChainStream, OptionsChainStreamBuilder, TradeStream,
    TradeStreamBuilder,
};
pub use price_source::{PriceSource, PriceStreamBuilder};
