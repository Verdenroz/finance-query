//! Real-time price streaming: the Yahoo source, the shared reconnecting stream
//! machinery and the public update types.

mod alerts;
mod batch;
#[cfg(feature = "polygon")]
pub(crate) mod book;
pub(crate) mod client;
#[cfg(all(test, feature = "dataframe"))]
mod dataframe_tests;
#[cfg(feature = "fred")]
mod economic;
pub(crate) mod handle;
mod news;
#[cfg(feature = "polygon")]
pub(crate) mod options;
pub(crate) mod pricing;
pub(crate) mod source;
mod subscription;
#[cfg(feature = "polygon")]
pub(crate) mod trades;
pub(crate) mod yahoo;

pub use alerts::{
    AlertCondition, AlertConditionKind, AlertEvaluator, AlertEvent, AlertExt, AlertRule,
    AlertStream,
};
pub use batch::{Batched, StreamBatchExt};
#[cfg(feature = "polygon")]
pub use book::{BookLevel, OrderBookUpdate};
pub use client::{PriceStream, StreamError, StreamResult};
#[cfg(feature = "fred")]
pub use economic::{EconomicStream, EconomicStreamBuilder, SeriesUpdate};
pub use news::{NewsStream, NewsStreamBuilder};
#[cfg(feature = "polygon")]
pub use options::{Greeks, OptionContractUpdate};
pub use pricing::{MarketHoursType, OptionType, PriceUpdate, QuoteType};
#[cfg(feature = "polygon")]
pub use trades::TradeTick;
