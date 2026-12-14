//! Real-time price streaming with pluggable provider backends.
//!
//! This module provides a Stream-based API for receiving real-time price updates,
//! similar to Kotlin Flow or Rx observables.
//!
//! # Overview
//!
//! A `StreamSource` trait abstracts the provider-specific transport and wire
//! protocol. Yahoo (`YahooStreamSource`) is the reference implementation,
//! with additional providers (e.g. Massive) supported through the same
//! abstraction.
//!
//! This module handles:
//!
//! - Provider-agnostic reconnection logic
//! - Subscription management with automatic heartbeats
//! - Protobuf message decoding (Yahoo)
//! - A clean Stream API for consuming updates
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
//!     match price.change_percent {
//!         Some(change) => println!("{}: ${:.2} ({change:+.2}%)", price.symbol, price.price),
//!         None => println!("{}: ${:.2}", price.symbol, price.price),
//!     }
//! }
//! # Ok(())
//! # }
//! ```

pub use finance_query_base::streaming::*;
pub(crate) use finance_query_base::support::streaming::{handle, source, update};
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
